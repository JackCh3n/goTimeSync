use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    http_port: u16,
    ntp_port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port(tcp: bool) -> u16 {
    if tcp {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    } else {
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }
}

fn start_server() -> Server {
    for _ in 0..20 {
        let http_port = free_port(true);
        let ntp_port = free_port(false);
        let mut child = Command::new(env!("CARGO_BIN_EXE_goTimeSync"))
            .args([
                "server",
                "-server-addr",
                &format!("127.0.0.1:{http_port}"),
                "-server-ntp-port",
                &ntp_port.to_string(),
                "-server-ntp=false",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if TcpStream::connect(("127.0.0.1", http_port)).is_ok() {
                return Server {
                    child,
                    http_port,
                    ntp_port,
                };
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    panic!("server did not become ready");
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
}

#[test]
fn cli_help_version_errors_and_missing_client() {
    let binary = env!("CARGO_BIN_EXE_goTimeSync");
    for args in [vec!["--help"], vec!["version"]] {
        let output = Command::new(binary).args(args).output().unwrap();
        assert!(output.status.success());
        assert!(!output.stdout.is_empty());
    }
    let invalid = Command::new(binary)
        .args(["server", "--bogus"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("unknown argument"));

    // Copy only this test binary into an isolated directory so no real Go client is found.
    let dir = std::env::temp_dir().join(format!("gotimesync-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let isolated = dir.join(if cfg!(windows) {
        "goTimeSync.exe"
    } else {
        "goTimeSync"
    });
    std::fs::copy(binary, &isolated).unwrap();
    let missing = Command::new(&isolated).arg("once").output().unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("client executable not found"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn http_keep_alive_pipelining_routes_and_body_limits() {
    let server = start_server();
    let mut stream = connect(server.http_port);
    stream.write_all(b"GET /time?probe=1 HTTP/1.1\r\nHost: localhost\r\n\r\nPOST /health HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc").unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let text = String::from_utf8(response).unwrap();
    assert!(
        text.starts_with("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ")
    );
    assert!(text.contains("\"time\":\"") && text.contains("\"unixMs\":"));
    assert!(text.contains("Connection: keep-alive\r\n\r\n"));
    assert!(text.contains("HTTP/1.1 405 Method Not Allowed\r\n"));
    assert!(text.contains("Allow: GET\r\n"));
    assert!(text.contains("Connection: close\r\n\r\nmethod not allowed\n"));
    assert_eq!(text.matches("HTTP/1.1").count(), 2);

    let mut stream = connect(server.http_port);
    stream
        .write_all(b"GET /health HTTP/1.1\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.ends_with("\r\n\r\nok"));

    let mut stream = connect(server.http_port);
    stream
        .write_all(b"GET /time HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 400 Bad Request\r\n"));
    assert!(response.ends_with("bad request\n"));
}

#[test]
fn ntp_answers_valid_requests_and_ignores_invalid_ones() {
    let server = start_server();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut request = [0u8; 48];
    request[0] = 0x1B;
    request[2] = 6;
    request[40..48].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    socket
        .send_to(&request, ("127.0.0.1", server.ntp_port))
        .unwrap();
    let mut response = [0u8; 2048];
    let (length, source) = socket.recv_from(&mut response).unwrap();
    assert_eq!(length, 48);
    assert_eq!(source.port(), server.ntp_port);
    assert_eq!(response[0], 0x1C);
    assert_eq!(response[1], 2);
    assert_eq!(response[2], 6);
    assert_eq!(&response[24..32], &request[40..48]);
    assert_eq!(&response[16..24], &response[40..48]);
    assert_ne!(&response[32..36], &[0, 0, 0, 0]);

    socket
        .send_to(&[0u8; 47], ("127.0.0.1", server.ntp_port))
        .unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(150)))
        .unwrap();
    assert!(socket.recv_from(&mut response).is_err());
}
