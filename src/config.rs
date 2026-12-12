use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub receiver_name: String,
    pub destination: PathBuf,
    pub max_transfer_bytes: u64,
    /// Native radio setup is opt-in and must never run from status commands.
    pub native_radio_enabled: bool,
    /// Public receive window; internal transport leases include setup margin.
    pub receive_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            receiver_name: "PaperDrop".into(),
            destination: "/mnt/us/documents".into(),
            max_transfer_bytes: 256 * 1024 * 1024,
            native_radio_enabled: false,
            receive_seconds: 120,
        }
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> io::Result<Self> {
        let config = match path {
            Some(path) => {
                let file = std::fs::File::open(path)?;
                serde_json::from_reader(file)?
            }
            None => Self::default(),
        };
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        if self.receiver_name.trim().is_empty()
            || self.receiver_name.len() > 63
            || self.receiver_name.chars().any(char::is_control)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid receiver name",
            ));
        }
        if !(1..=300).contains(&self.receive_seconds) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "receive_seconds must be in 1..=300",
            ));
        }
        if !self.destination.is_absolute() || self.max_transfer_bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "destination must be absolute and max_transfer_bytes must be positive",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_radio_is_disabled_and_sessions_are_finite_by_default() {
        let config = Config::default();
        assert!(!config.native_radio_enabled);
        assert_eq!(config.receive_seconds, 120);
        config.validate().unwrap();
    }

    #[test]
    fn rejects_unbounded_or_unknown_radio_configuration() {
        for seconds in [0, 301, u64::MAX] {
            let config = Config {
                receive_seconds: seconds,
                ..Config::default()
            };
            assert_eq!(
                config.validate().unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        let path = tempfile::tempdir().unwrap();
        let file = path.path().join("config.json");
        std::fs::write(
            &file,
            b"{\"native_radio_enabled\":true,\"continuous\":true}",
        )
        .unwrap();
        assert!(Config::load(Some(&file)).is_err());
    }
}
