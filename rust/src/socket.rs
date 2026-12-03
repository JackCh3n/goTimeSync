use socket2::Socket;
use std::io;
use std::net::{TcpListener, UdpSocket};

fn tune(socket: &Socket, size: usize) -> io::Result<()> {
    if size == 0 {
        return Ok(());
    }
    socket.set_recv_buffer_size(size)?;
    socket.set_send_buffer_size(size)
}

/// Called after bind, before accept/recv: inherited by accepted TCP sockets.
pub fn tune_tcp(listener: TcpListener, size: usize) -> (TcpListener, io::Result<()>) {
    if size == 0 {
        return (listener, Ok(()));
    }
    // socket2 consumes and returns the same OS handle; no duplicate socket is leaked.
    let socket = Socket::from(listener);
    let result = tune(&socket, size);
    (socket.into(), result)
}

pub fn tune_udp(socket: UdpSocket, size: usize) -> (UdpSocket, io::Result<()>) {
    if size == 0 {
        return (socket, Ok(()));
    }
    let raw = Socket::from(socket);
    let result = tune(&raw, size);
    (raw.into(), result)
}

/// A tuning failure is advisory and must never prevent serving.
pub fn configure_or_warn<T>(label: &str, configure: impl FnOnce() -> (T, io::Result<()>)) -> T {
    let (value, result) = configure();
    if let Err(error) = result {
        eprintln!(
            "warning: {label} socket buffer configuration failed (using system values): {error}"
        );
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_keeps_default_buffers() {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let raw = Socket::from(tcp);
        let tcp_default = raw.recv_buffer_size().unwrap();
        let tcp: TcpListener = raw.into();
        let raw = Socket::from(udp);
        let udp_default = raw.recv_buffer_size().unwrap();
        let udp: UdpSocket = raw.into();
        let (tcp, result) = tune_tcp(tcp, 0);
        result.unwrap();
        let (udp, result) = tune_udp(udp, 0);
        result.unwrap();
        assert_eq!(Socket::from(tcp).recv_buffer_size().unwrap(), tcp_default);
        assert_eq!(Socket::from(udp).recv_buffer_size().unwrap(), udp_default);
    }

    #[test]
    fn sets_tcp_and_udp_receive_and_send_buffers_before_serving() {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let tcp_addr = tcp.local_addr().unwrap();
        let udp_addr = udp.local_addr().unwrap();
        let (tcp, result) = tune_tcp(tcp, 64 * 1024);
        result.unwrap();
        let (udp, result) = tune_udp(udp, 128 * 1024);
        result.unwrap();
        assert_eq!(tcp.local_addr().unwrap(), tcp_addr);
        assert_eq!(udp.local_addr().unwrap(), udp_addr);
        // OS/platform may double or clamp values, but must not silently keep the old size.
        for (socket, requested) in [
            (Socket::from(tcp), 64 * 1024),
            (Socket::from(udp), 128 * 1024),
        ] {
            assert!(socket.recv_buffer_size().unwrap() >= requested);
            assert!(socket.send_buffer_size().unwrap() >= requested);
        }
    }
}
