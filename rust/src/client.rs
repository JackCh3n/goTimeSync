use crate::client_executable;
use crate::config::Config;
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct CalibrationProcess(Child);

impl Drop for CalibrationProcess {
    fn drop(&mut self) {
        // Force termination: the Go client's graceful stop is signal/platform specific.
        if let Err(error) = self.0.kill() {
            eprintln!("warning: failed to stop calibration client: {error}");
        }
        if let Err(error) = self.0.wait() {
            eprintln!("warning: failed to reap calibration client: {error}");
        }
    }
}

pub fn calibration_args(config: &Config) -> Vec<String> {
    [
        "run".to_owned(),
        "-source".to_owned(),
        "ntp".to_owned(),
        "-ntp-server".to_owned(),
        config.ntp_server.clone(),
        "-interval".to_owned(),
        config.interval.to_string(),
        "-timeout".to_owned(),
        config.timeout.to_string(),
        "-min-offset".to_owned(),
        config.min_offset.to_string(),
        "-max-offset".to_owned(),
        config.max_offset.to_string(),
    ]
    .to_vec()
}

/// Missing/unstartable client is advisory: the standalone Rust time server still works.
pub fn spawn_calibration(
    executable: &Path,
    client: &Path,
    config: &Config,
) -> Option<CalibrationProcess> {
    if !client.is_file() {
        eprintln!(
            "warning: calibration client not found: {}; serving without self-calibration",
            client.display()
        );
        return None;
    }
    match Command::new(client)
        .args(calibration_args(config))
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            eprintln!(
                "calibration client started from {} (pid {})",
                executable.display(),
                child.id()
            );
            Some(CalibrationProcess(child))
        }
        Err(error) => {
            eprintln!("warning: failed to start calibration client {}: {error}; serving without self-calibration", client.display());
            None
        }
    }
}

pub fn spawn_for_current_process(config: &Config) -> Option<CalibrationProcess> {
    let executable = env::current_exe().unwrap_or_else(|_| PathBuf::from("goTimeSync"));
    spawn_calibration(&executable, &client_executable(&executable), config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_arguments_match_go_client_flags() {
        let config = Config {
            ntp_server: "127.0.0.1:123".into(),
            interval: 60,
            timeout: 3,
            min_offset: -10,
            max_offset: 100,
            ..Config::default()
        };
        assert_eq!(
            calibration_args(&config),
            [
                "run",
                "-source",
                "ntp",
                "-ntp-server",
                "127.0.0.1:123",
                "-interval",
                "60",
                "-timeout",
                "3",
                "-min-offset",
                "-10",
                "-max-offset",
                "100"
            ]
        );
    }

    #[test]
    fn missing_client_is_nonfatal() {
        assert!(spawn_calibration(
            Path::new("goTimeSync"),
            Path::new("missing-calibration-client"),
            &Config::default()
        )
        .is_none());
    }
}
