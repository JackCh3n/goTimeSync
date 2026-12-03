use crate::timefmt;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, SystemTime};

pub const MAX_LINE_BYTES: usize = 8 * 1024;
pub const MAX_HEADER_BYTES: usize = 32 * 1024;
pub const MAX_BODY_BYTES: u64 = 1024 * 1024;
pub const IO_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Time,
    Health,
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub route: Route,
    pub keep_alive: bool,
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_line_limited<R: BufRead>(
    reader: &mut R,
    line: &mut Vec<u8>,
    limit: usize,
) -> io::Result<bool> {
    line.clear();
    let read = reader
        .by_ref()
        .take(limit as u64 + 1)
        .read_until(b'\n', line)?;
    if read == 0 {
        return Ok(false);
    }
    if read > limit || line.last() != Some(&b'\n') {
        return Err(invalid_data("HTTP line exceeds limit"));
    }
    Ok(true)
}

fn strip_line_ending(mut line: &[u8]) -> &[u8] {
    if line.ends_with(b"\r\n") {
        line = &line[..line.len() - 2];
    } else if line.ends_with(b"\n") {
        line = &line[..line.len() - 1];
    }
    line
}

fn trim_ows(mut value: &[u8]) -> &[u8] {
    while value.first() == Some(&b' ') || value.first() == Some(&b'\t') {
        value = &value[1..];
    }
    while value.last() == Some(&b' ') || value.last() == Some(&b'\t') {
        value = &value[..value.len() - 1];
    }
    value
}

pub fn read_request<R: BufRead>(reader: &mut R, line: &mut Vec<u8>) -> io::Result<Option<Request>> {
    if !read_line_limited(reader, line, MAX_LINE_BYTES)? {
        return Ok(None);
    }
    let mut header_bytes = line.len();
    let (method, route, version_11) = {
        let request_line = strip_line_ending(line);
        let mut parts = request_line
            .split(|&b| b == b' ')
            .filter(|part| !part.is_empty());
        let method = parts.next().ok_or_else(|| invalid_data("missing method"))?;
        let target = parts.next().ok_or_else(|| invalid_data("missing target"))?;
        let version = parts
            .next()
            .ok_or_else(|| invalid_data("missing version"))?;
        if parts.next().is_some() || (version != b"HTTP/1.1" && version != b"HTTP/1.0") {
            return Err(invalid_data("invalid request line"));
        }
        let method = if method == b"GET" {
            Method::Get
        } else {
            Method::Other
        };
        let path = target.split(|&b| b == b'?').next().unwrap_or(target);
        let route = if path == b"/time" {
            Route::Time
        } else if path == b"/health" {
            Route::Health
        } else {
            Route::NotFound
        };
        (method, route, version == b"HTTP/1.1")
    };

    let mut content_length = None;
    let mut connection_close = false;
    let mut connection_keep_alive = false;
    loop {
        if !read_line_limited(reader, line, MAX_LINE_BYTES)? {
            return Err(invalid_data("unexpected EOF in headers"));
        }
        header_bytes += line.len();
        if header_bytes > MAX_HEADER_BYTES {
            return Err(invalid_data("HTTP headers exceed limit"));
        }
        let header_line = strip_line_ending(line);
        if header_line.is_empty() {
            break;
        }
        let colon = header_line
            .iter()
            .position(|&b| b == b':')
            .ok_or_else(|| invalid_data("invalid header"))?;
        let name = &header_line[..colon];
        let value = trim_ows(&header_line[colon + 1..]);
        if name.eq_ignore_ascii_case(b"content-length") {
            let text = std::str::from_utf8(value).map_err(|_| invalid_data("invalid length"))?;
            let parsed = text
                .parse::<u64>()
                .map_err(|_| invalid_data("invalid content length"))?;
            if parsed > MAX_BODY_BYTES {
                return Err(invalid_data("request body exceeds limit"));
            }
            if let Some(previous) = content_length {
                if previous != parsed {
                    return Err(invalid_data("conflicting content lengths"));
                }
            }
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case(b"connection") {
            for token in value.split(|&b| b == b',').map(trim_ows) {
                if token.eq_ignore_ascii_case(b"close") {
                    connection_close = true;
                } else if token.eq_ignore_ascii_case(b"keep-alive") {
                    connection_keep_alive = true;
                }
            }
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            return Err(invalid_data("transfer encoding is not supported"));
        }
    }

    if let Some(length) = content_length {
        let mut remaining = length;
        let mut discard = [0u8; 1024];
        while remaining > 0 {
            let amount = remaining.min(discard.len() as u64) as usize;
            reader.read_exact(&mut discard[..amount])?;
            remaining -= amount as u64;
        }
    }
    let keep_alive = if version_11 {
        !connection_close
    } else {
        connection_keep_alive && !connection_close
    };
    Ok(Some(Request {
        method,
        route,
        keep_alive,
    }))
}

pub fn write_response<W: Write>(
    writer: &mut W,
    status: &str,
    content_type: &str,
    body: &[u8],
    keep_alive: bool,
    allow_get: bool,
) -> io::Result<()> {
    write!(
        writer,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n",
        status,
        content_type,
        body.len()
    )?;
    if allow_get {
        writer.write_all(b"Allow: GET\r\n")?;
    }
    write!(
        writer,
        "Connection: {}\r\n\r\n",
        if keep_alive { "keep-alive" } else { "close" }
    )?;
    writer.write_all(body)
}

pub fn handle_request<W: Write>(
    writer: &mut W,
    request: &Request,
    time_body: &mut Vec<u8>,
) -> io::Result<()> {
    if request.method != Method::Get {
        if request.route != Route::NotFound {
            return write_response(
                writer,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"method not allowed\n",
                request.keep_alive,
                true,
            );
        }
        return write_response(
            writer,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"404 page not found\n",
            request.keep_alive,
            false,
        );
    }
    match request.route {
        Route::Time => {
            let (seconds, nanos) = timefmt::time_parts(SystemTime::now());
            timefmt::time_json_into(time_body, seconds, nanos);
            write_response(
                writer,
                "200 OK",
                "application/json",
                time_body.as_slice(),
                request.keep_alive,
                false,
            )
        }
        Route::Health => write_response(
            writer,
            "200 OK",
            "text/plain; charset=utf-8",
            b"ok",
            request.keep_alive,
            false,
        ),
        Route::NotFound => write_response(
            writer,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"404 page not found\n",
            request.keep_alive,
            false,
        ),
    }
}

pub fn handle_connection(stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.set_nodelay(true)?;
    let mut reader = BufReader::with_capacity(8 * 1024, stream.try_clone()?);
    let mut writer = BufWriter::new(stream);
    let mut line = Vec::with_capacity(MAX_LINE_BYTES);
    let mut time_body = Vec::with_capacity(128);
    loop {
        let request = match read_request(&mut reader, &mut line) {
            Ok(Some(request)) => request,
            Ok(None) => return Ok(()),
            Err(e) => {
                let _ = write_response(
                    &mut writer,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    b"bad request\n",
                    false,
                    false,
                );
                let _ = writer.flush();
                return Err(e);
            }
        };
        let keep_alive = request.keep_alive;
        handle_request(&mut writer, &request, &mut time_body)?;
        writer.flush()?;
        if !keep_alive {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parser_consumes_body_and_handles_pipeline() {
        let input = b"POST /time?probe=1 HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n\r\nabcGET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut reader = BufReader::new(Cursor::new(input));
        let mut line = Vec::with_capacity(MAX_LINE_BYTES);
        let pointer = line.as_ptr();
        let capacity = line.capacity();
        let first = read_request(&mut reader, &mut line).unwrap().unwrap();
        assert_eq!(
            (first.method, first.route, first.keep_alive),
            (Method::Other, Route::Time, true)
        );
        let second = read_request(&mut reader, &mut line).unwrap().unwrap();
        assert_eq!(
            (second.method, second.route, second.keep_alive),
            (Method::Get, Route::Health, false)
        );
        assert!(read_request(&mut reader, &mut line).unwrap().is_none());
        assert_eq!(line.as_ptr(), pointer);
        assert_eq!(line.capacity(), capacity);
    }

    #[test]
    fn parser_validates_headers_and_limits() {
        for input in [
            &b"GET /time HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
            &b"GET /time HTTP/1.1\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n"[..],
            &b"GET /time HTTP/1.1\r\nBroken\r\n\r\n"[..],
            &b"GET /time HTTP/9.9\r\n\r\n"[..],
            &b"GET /time HTTP/1.1\r\nContent-Length: 1048577\r\n\r\n"[..],
        ] {
            assert!(
                read_request(&mut BufReader::new(Cursor::new(input)), &mut Vec::new()).is_err()
            );
        }
        let oversized = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(MAX_LINE_BYTES));
        assert_eq!(
            read_request(&mut BufReader::new(Cursor::new(oversized)), &mut Vec::new())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        let mut too_many = b"GET / HTTP/1.1\r\n".to_vec();
        too_many.extend(
            std::iter::repeat_n(b"X: a\r\n".as_slice(), 6000)
                .flatten()
                .copied(),
        );
        too_many.extend_from_slice(b"\r\n");
        assert!(read_request(&mut BufReader::new(Cursor::new(too_many)), &mut Vec::new()).is_err());
    }

    #[test]
    fn parser_handles_http_10_and_connection_tokens() {
        for (input, expected) in [
            (&b"GET /health HTTP/1.0\r\n\r\n"[..], false),
            (
                &b"GET /health HTTP/1.0\r\nConnection: keep-alive, Foo\r\n\r\n"[..],
                true,
            ),
            (
                &b"GET /health HTTP/1.1\r\nConnection: keep-alive, CLOSE\r\n\r\n"[..],
                false,
            ),
        ] {
            assert_eq!(
                read_request(&mut BufReader::new(Cursor::new(input)), &mut Vec::new())
                    .unwrap()
                    .unwrap()
                    .keep_alive,
                expected
            );
        }
    }

    #[test]
    fn response_has_length_connection_and_allow_headers() {
        let mut output = Vec::new();
        write_response(
            &mut output,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"method not allowed\n",
            true,
            true,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "HTTP/1.1 405 Method Not Allowed\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 19\r\nAllow: GET\r\nConnection: keep-alive\r\n\r\nmethod not allowed\n");
    }

    #[test]
    fn routes_render_expected_bodies() {
        let mut body = Vec::with_capacity(128);
        for (request, expected) in [
            (Request { method: Method::Get, route: Route::Health, keep_alive: false }, "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"),
            (Request { method: Method::Get, route: Route::NotFound, keep_alive: false }, "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 19\r\nConnection: close\r\n\r\n404 page not found\n"),
        ] {
            let mut output = Vec::new();
            handle_request(&mut output, &request, &mut body).unwrap();
            assert_eq!(String::from_utf8(output).unwrap(), expected);
        }
        let mut output = Vec::new();
        handle_request(
            &mut output,
            &Request {
                method: Method::Get,
                route: Route::Time,
                keep_alive: true,
            },
            &mut body,
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("\"unixMs\":"));
        assert!(text.ends_with("}\n"));
    }
}
