use crate::timefmt;
use std::io;
use std::net::UdpSocket;
use std::time::SystemTime;

const NTP_EPOCH_OFFSET: i64 = 2_208_988_800;

pub fn is_valid_ntp_request(packet: &[u8]) -> bool {
    packet.len() == 48 && packet[0] & 0x07 == 3
}

pub fn ntp_timestamp(seconds: i64, nanos: u32) -> (u32, u32) {
    let seconds = (seconds + NTP_EPOCH_OFFSET) as u32;
    let fraction = ((nanos as u64) * (1u64 << 32)) / 1_000_000_000;
    (seconds, fraction as u32)
}

fn put_u32(output: &mut [u8], value: u32) {
    output.copy_from_slice(&value.to_be_bytes());
}

/// All 48 bytes are overwritten; callers may reuse the same response buffer.
pub fn build_ntp_response(
    response: &mut [u8; 48],
    request: &[u8],
    receive: (i64, u32),
    transmit: (i64, u32),
) -> bool {
    if !is_valid_ntp_request(request) {
        return false;
    }
    let version = (request[0] >> 3) & 0x07;
    let version = if version == 0 { 3 } else { version };
    response[0] = (version << 3) | 4;
    response[1] = 2;
    response[2] = request[2];
    response[3] = 0xFA;
    put_u32(&mut response[4..8], 327);
    put_u32(&mut response[8..12], 65);
    response[12..16].copy_from_slice(b"LOCL");
    let (reference_seconds, reference_fraction) = ntp_timestamp(transmit.0, transmit.1);
    put_u32(&mut response[16..20], reference_seconds);
    put_u32(&mut response[20..24], reference_fraction);
    response[24..32].copy_from_slice(&request[40..48]);
    let (receive_seconds, receive_fraction) = ntp_timestamp(receive.0, receive.1);
    put_u32(&mut response[32..36], receive_seconds);
    put_u32(&mut response[36..40], receive_fraction);
    put_u32(&mut response[40..44], reference_seconds);
    put_u32(&mut response[44..48], reference_fraction);
    true
}

/// Single blocking read loop with buffers allocated once per socket.
pub fn serve_ntp(socket: UdpSocket) -> io::Result<()> {
    let mut request = [0u8; 2048];
    let mut response = [0u8; 48];
    loop {
        let (length, source) = socket.recv_from(&mut request)?;
        let receive = timefmt::time_parts(SystemTime::now());
        let transmit = timefmt::time_parts(SystemTime::now());
        if build_ntp_response(&mut response, &request[..length], receive, transmit) {
            if let Err(e) = socket.send_to(&response, source) {
                eprintln!("NTP write error: {}", e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_wrong_length_and_mode() {
        let mut request = [0u8; 48];
        request[0] = 0x1B;
        assert!(is_valid_ntp_request(&request));
        request[0] = 0x1C;
        assert!(!is_valid_ntp_request(&request));
        assert!(!is_valid_ntp_request(&request[..47]));
        assert!(!is_valid_ntp_request(&[0u8; 49][..]));
    }

    #[test]
    fn response_has_server_mode_and_originate_echo() {
        let mut request = [0u8; 48];
        request[0] = 0x1B;
        request[2] = 6;
        request[40..48].copy_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
        let mut response = [0u8; 48];
        assert!(build_ntp_response(
            &mut response,
            &request,
            (0, 0),
            (1, 500_000_000)
        ));
        assert_eq!(response[0], 0x1C);
        assert_eq!(response[1], 2);
        assert_eq!(response[2], 6);
        assert_eq!(response[3], 0xFA);
        assert_eq!(&response[12..16], b"LOCL");
        assert_eq!(&response[24..32], &request[40..48]);
        assert_eq!(&response[16..24], &response[40..48]);
        assert_eq!(&response[32..36], &2_208_988_800u32.to_be_bytes());
        assert_eq!(&response[36..40], &[0, 0, 0, 0]);
        assert_eq!(&response[44..48], &2_147_483_648u32.to_be_bytes());
    }

    #[test]
    fn timestamp_uses_ntp_epoch_and_fixed_point_fraction() {
        assert_eq!(ntp_timestamp(0, 0), (2_208_988_800, 0));
        assert_eq!(
            ntp_timestamp(0, 500_000_000),
            (2_208_988_800, 2_147_483_648)
        );
    }

    #[test]
    fn invalid_request_leaves_buffer_unchanged_and_reuse_overwrites_all_bytes() {
        let mut response = [0xAA; 48];
        assert!(!build_ntp_response(
            &mut response,
            &[0u8; 48],
            (0, 0),
            (0, 0)
        ));
        assert_eq!(response, [0xAA; 48]);
        let mut request = [0u8; 48];
        request[0] = 0x1B;
        assert!(build_ntp_response(&mut response, &request, (0, 0), (0, 0)));
        assert_eq!(response[0], 0x1C);
        assert_eq!(&response[32..36], &2_208_988_800u32.to_be_bytes());
        assert_eq!(&response[36..40], &[0, 0, 0, 0]);
    }
}
