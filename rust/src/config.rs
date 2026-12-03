use std::env;

pub const DEFAULT_SERVER_ADDR: &str = ":8080";
pub const DEFAULT_SERVER_NTP_PORT: &str = "123";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub server_addr: String,
    pub server_ntp_port: String,
    pub server_tcp_buffer: usize,
    pub server_udp_buffer: usize,
    pub server_ntp: bool,
    pub server_ntp_serve: bool,
    pub ntp_server: String,
    pub interval: u64,
    pub timeout: u64,
    pub min_offset: i64,
    pub max_offset: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_addr: DEFAULT_SERVER_ADDR.to_owned(),
            server_ntp_port: DEFAULT_SERVER_NTP_PORT.to_owned(),
            server_tcp_buffer: 0,
            server_udp_buffer: 0,
            server_ntp: true,
            server_ntp_serve: true,
            ntp_server: "pool.ntp.org:123".to_owned(),
            interval: 3600,
            timeout: 5,
            min_offset: 0,
            max_offset: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Server(Config),
    Version,
    Help,
    Client(Vec<String>),
}

pub const CLIENT_COMMANDS: [&str; 7] = [
    "run",
    "once",
    "install",
    "uninstall",
    "status",
    "doctor",
    "service",
];

pub fn is_client_command(command: &str) -> bool {
    CLIENT_COMMANDS.contains(&command)
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let command = args.next();
    if command.as_deref().is_some_and(is_client_command) {
        return Ok(Command::Client(
            std::iter::once(command.unwrap()).chain(args).collect(),
        ));
    }
    let mut config = Config::default();
    let mut saw_server_flag = false;
    let mut pending = None;
    while let Some(arg) = pending.take().or_else(|| args.next()) {
        let (name, value) =
            split_flag(&arg).ok_or_else(|| format!("unknown argument: {arg} (try --help)"))?;
        if name == "help" || name == "h" {
            return Ok(Command::Help);
        }
        if ![
            "server-addr",
            "server-ntp-port",
            "server-tcp-buffer",
            "server-udp-buffer",
            "server-ntp",
            "server-ntp-serve",
            "ntp-server",
            "interval",
            "timeout",
            "min-offset",
            "max-offset",
        ]
        .contains(&name)
        {
            return Err(format!("unknown argument: {arg} (try --help)"));
        }
        saw_server_flag = true;
        let value = match value {
            Some(value) if !value.is_empty() => value.to_owned(),
            Some(_) => return Err(format!("--{name} requires a value")),
            None if matches!(name, "server-ntp" | "server-ntp-serve") => match args.next() {
                Some(next)
                    if ["true", "false", "1", "0", "t", "f", "TRUE", "FALSE"]
                        .contains(&next.as_str()) =>
                {
                    next
                }
                Some(next) => {
                    pending = Some(next);
                    "true".to_owned()
                }
                None => "true".to_owned(),
            },
            None => args
                .next()
                .filter(|v| !v.starts_with('-') || v.parse::<i64>().is_ok())
                .ok_or_else(|| format!("--{name} requires a value"))?,
        };
        match name {
            "server-addr" => config.server_addr = value,
            "server-ntp-port" => config.server_ntp_port = value,
            "server-tcp-buffer" => config.server_tcp_buffer = parse_size(name, &value)?,
            "server-udp-buffer" => config.server_udp_buffer = parse_size(name, &value)?,
            "server-ntp" => config.server_ntp = parse_bool(name, &value)?,
            "server-ntp-serve" => config.server_ntp_serve = parse_bool(name, &value)?,
            "ntp-server" => config.ntp_server = value,
            "interval" => config.interval = parse_nonnegative(name, &value)?,
            "timeout" => config.timeout = parse_nonnegative(name, &value)?,
            "min-offset" => {
                config.min_offset = value
                    .parse()
                    .map_err(|_| format!("invalid value for --{name}: {value}"))?
            }
            "max-offset" => {
                config.max_offset = value
                    .parse()
                    .map_err(|_| format!("invalid value for --{name}: {value}"))?
            }
            _ => unreachable!(),
        }
    }
    match command.as_deref() {
        Some("server") => Ok(Command::Server(config)),
        Some("version") if !saw_server_flag => Ok(Command::Version),
        Some("--help" | "-h") | None if !saw_server_flag => Ok(Command::Help),
        Some("version") => Err("version does not accept server arguments".to_owned()),
        _ => Err("unknown command (try --help)".to_owned()),
    }
}

fn split_flag(arg: &str) -> Option<(&str, Option<&str>)> {
    let rest = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-'))?;
    Some(match rest.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (rest, None),
    })
}

fn parse_bool(name: &str, value: &str) -> Result<bool, String> {
    match value {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Ok(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Ok(false),
        _ => Err(format!("invalid boolean for --{name}: {value}")),
    }
}

fn parse_nonnegative(name: &str, value: &str) -> Result<u64, String> {
    value
        .parse()
        .map_err(|_| format!("invalid value for --{name}: {value}"))
}

fn parse_size(name: &str, value: &str) -> Result<usize, String> {
    let size = value
        .parse::<usize>()
        .map_err(|_| format!("invalid value for --{name}: {value}"))?;
    if size > i32::MAX as usize {
        return Err(format!(
            "value for --{name} exceeds socket buffer range: {value}"
        ));
    }
    Ok(size)
}

pub fn parse_cli() -> Result<Command, String> {
    parse_args(env::args().skip(1))
}

pub fn help() -> &'static str {
    "goTimeSync - lightweight HTTP/NTP time server (Rust)\n\n\
Usage:\n  goTimeSync server [options]\n  goTimeSync version\n  goTimeSync --help\n\n\
Server options:\n  --server-addr ADDR          HTTP listen address (default :8080)\n  --server-ntp-port PORT      NTP UDP port (default 123)\n  --server-tcp-buffer BYTES   TCP receive/send buffer, 0=system default\n  --server-udp-buffer BYTES   UDP receive/send buffer, 0=system default\n  --server-ntp BOOL           Spawn Go client self-calibration (default true)\n  --server-ntp-serve BOOL     Serve NTP over UDP (default true)\n  --ntp-server ADDR           Calibration source (default pool.ntp.org:123)\n  --interval SECONDS          Calibration interval (default 3600)\n  --timeout SECONDS           Client request timeout (default 5)\n  --min-offset MS             Minimum offset guard (default 0)\n  --max-offset MS             Maximum offset guard (default 0)\n\n\
Both --option value and --option=value are accepted. Single-dash Go-style\nflags are also accepted. UDP 123 may require administrator privileges."
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn defaults_match_go() {
        assert_eq!(
            parse(&["server"]).unwrap(),
            Command::Server(Config::default())
        );
    }

    #[test]
    fn accepts_space_equals_and_go_single_dash() {
        let expected = Command::Server(Config {
            server_addr: "127.0.0.1:18080".into(),
            server_ntp_port: "18123".into(),
            server_tcp_buffer: 65536,
            server_udp_buffer: 131072,
            ..Config::default()
        });
        assert_eq!(
            parse(&[
                "server",
                "--server-addr",
                "127.0.0.1:18080",
                "--server-ntp-port=18123",
                "-server-tcp-buffer",
                "65536",
                "--server-udp-buffer=131072"
            ])
            .unwrap(),
            expected
        );
    }

    #[test]
    fn rejects_bad_flags_and_values() {
        for args in [
            vec!["server", "--bogus"],
            vec!["server", "--server-addr"],
            vec!["server", "--server-addr="],
            vec!["server", "--server-tcp-buffer", "-1"],
            vec!["server", "--server-udp-buffer", "abc"],
            vec!["version", "--server-addr", ":1"],
            vec!["server", "--interval", "-1"],
        ] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
        assert_eq!(parse(&["version"]).unwrap(), Command::Version);
        assert_eq!(parse(&["--help"]).unwrap(), Command::Help);
        assert_eq!(parse(&["server", "--help"]).unwrap(), Command::Help);
    }

    #[test]
    fn self_calibration_flags_accept_go_syntax() {
        let config = match parse(&[
            "server",
            "-server-ntp=false",
            "-ntp-server=127.0.0.1:123",
            "-interval",
            "60",
            "--timeout=3",
            "-min-offset",
            "-10",
            "--max-offset",
            "100",
        ])
        .unwrap()
        {
            Command::Server(config) => config,
            other => panic!("{other:?}"),
        };
        assert!(!config.server_ntp);
        assert_eq!(config.ntp_server, "127.0.0.1:123");
        assert_eq!(
            (
                config.interval,
                config.timeout,
                config.min_offset,
                config.max_offset
            ),
            (60, 3, -10, 100)
        );
        assert!(matches!(
            parse(&["server", "--server-ntp"]).unwrap(),
            Command::Server(Config {
                server_ntp: true,
                ..
            })
        ));
        assert!(matches!(
            parse(&["server", "-server-ntp-serve=false"]).unwrap(),
            Command::Server(Config {
                server_ntp_serve: false,
                ..
            })
        ));
        assert!(parse(&["server", "-server-ntp=maybe"]).is_err());
    }

    #[test]
    fn client_commands_are_forwarded_verbatim() {
        for command in CLIENT_COMMANDS {
            assert!(is_client_command(command));
            assert!(!is_client_command("server"));
            assert_eq!(
                parse(&[command, "--anything", "value"]).unwrap(),
                Command::Client(vec![command.into(), "--anything".into(), "value".into()])
            );
        }
    }
}
