mod client;
mod config;
mod http;
mod ntp;
mod socket;
mod timefmt;

use config::{Command, Config};
use std::env;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

pub fn version() -> &'static str {
    option_env!("GOTIMESYNC_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Resolve next to the current executable, not relative to the working directory.
pub fn client_executable(executable: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "goTimeSync-client.exe"
    } else {
        "goTimeSync-client"
    };
    executable.with_file_name(name)
}

pub fn run_client(client: &Path, args: &[String]) -> Result<ExitCode, String> {
    if !client.is_file() {
        return Err(format!(
            "client executable not found: {}; place the goTimeSync Go client binary next to goTimeSync",
            client.display()
        ));
    }
    let status = std::process::Command::new(client)
        .args(args)
        .status()
        .map_err(|e| format!("failed to start {}: {}", client.display(), e))?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn normalize_bind_addr(addr: &str) -> String {
    if let Some(port) = addr.strip_prefix(':') {
        format!("0.0.0.0:{}", port)
    } else {
        addr.to_owned()
    }
}

fn ntp_bind_addr(config: &Config) -> String {
    let addr = config.server_ntp_port.as_str();
    if addr.starts_with('[') || (!addr.starts_with(':') && addr.matches(':').count() == 1) {
        addr.to_owned()
    } else if let Some(port) = addr.strip_prefix(':') {
        format!("0.0.0.0:{}", port)
    } else {
        format!("0.0.0.0:{}", addr)
    }
}

fn serve(config: Config) -> Result<(), String> {
    let _calibration = if config.server_ntp {
        client::spawn_for_current_process(&config)
    } else {
        None
    };
    let http_addr = normalize_bind_addr(&config.server_addr);
    let mut http = TcpListener::bind(&http_addr)
        .map_err(|e| format!("bind HTTP {} failed: {}", http_addr, e))?;
    http = socket::configure_or_warn("TCP", || socket::tune_tcp(http, config.server_tcp_buffer));

    // Match Go server: NTP failure degrades to HTTP-only, HTTP bind failure is fatal.
    let ntp_addr = ntp_bind_addr(&config);
    let ntp_result = if config.server_ntp_serve {
        UdpSocket::bind(&ntp_addr)
    } else {
        Err(std::io::Error::other("disabled by -server-ntp-serve=false"))
    };
    match ntp_result {
        Ok(ntp) => {
            let ntp = socket::configure_or_warn("UDP", || {
                socket::tune_udp(ntp, config.server_udp_buffer)
            });
            eprintln!(
                "NTP listening on {}",
                ntp.local_addr().map_err(|e| e.to_string())?
            );
            thread::spawn(move || {
                if let Err(e) = ntp::serve_ntp(ntp) {
                    eprintln!("NTP server stopped: {}", e);
                }
            });
        }
        Err(error) => {
            eprintln!("warning: NTP server unavailable at {ntp_addr}, serving HTTP only: {error}")
        }
    }
    eprintln!(
        "HTTP listening on {}",
        http.local_addr().map_err(|e| e.to_string())?
    );
    for stream in http.incoming() {
        let stream = stream.map_err(|e| format!("HTTP accept failed: {}", e))?;
        thread::spawn(move || {
            if let Err(error) = http::handle_connection(stream) {
                // Read/write timeouts and malformed client disconnects are per-connection.
                eprintln!("HTTP connection error: {error}");
            }
        });
    }
    Ok(())
}

fn main() -> ExitCode {
    match config::parse_cli() {
        Ok(Command::Server(config)) => match serve(config) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Command::Version) => {
            println!("goTimeSync {}", version());
            ExitCode::SUCCESS
        }
        Ok(Command::Help) => {
            println!("{}", config::help());
            ExitCode::SUCCESS
        }
        Ok(Command::Client(args)) => {
            let executable = env::current_exe().unwrap_or_else(|_| PathBuf::from("goTimeSync"));
            match run_client(&client_executable(&executable), &args) {
                Ok(code) => code,
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_prefers_build_override_then_package_version() {
        let expected = option_env!("GOTIMESYNC_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        assert_eq!(version(), expected);
        assert!(!version().is_empty());
    }

    #[test]
    fn client_is_resolved_next_to_executable() {
        let executable = Path::new(if cfg!(windows) {
            r"C:\app\goTimeSync.exe"
        } else {
            "/app/goTimeSync"
        });
        assert_eq!(
            client_executable(executable).file_name().unwrap(),
            if cfg!(windows) {
                "goTimeSync-client.exe"
            } else {
                "goTimeSync-client"
            }
        );
        assert_eq!(client_executable(executable).parent(), executable.parent());
    }

    #[test]
    fn missing_client_has_actionable_error() {
        let missing = Path::new("definitely-missing-goTimeSync-client");
        let error = run_client(missing, &[]).unwrap_err();
        assert!(error.contains("client executable not found"));
        assert!(error.contains("next to goTimeSync"));
    }

    #[test]
    fn ntp_bind_supports_port_host_port_and_ipv6() {
        let mut config = Config::default();
        assert_eq!(ntp_bind_addr(&config), "0.0.0.0:123");
        config.server_ntp_port = "12345".into();
        assert_eq!(ntp_bind_addr(&config), "0.0.0.0:12345");
        config.server_ntp_port = "127.0.0.1:123".into();
        assert_eq!(ntp_bind_addr(&config), "127.0.0.1:123");
        config.server_ntp_port = "[::1]:123".into();
        assert_eq!(ntp_bind_addr(&config), "[::1]:123");
    }

    #[test]
    fn empty_host_bind_addresses_are_normalized() {
        assert_eq!(normalize_bind_addr(":8080"), "0.0.0.0:8080");
        assert_eq!(normalize_bind_addr("127.0.0.1:8080"), "127.0.0.1:8080");
        assert_eq!(normalize_bind_addr("[::]:8080"), "[::]:8080");
        let config = Config {
            server_ntp_port: ":123".into(),
            ..Config::default()
        };
        assert_eq!(ntp_bind_addr(&config), "0.0.0.0:123");
    }

    #[test]
    fn client_directories_are_rejected() {
        assert!(run_client(Path::new("."), &[]).is_err());
    }
}
