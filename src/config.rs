use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub receiver_name: String,
    pub destination: PathBuf,
    pub max_transfer_bytes: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            receiver_name: "PaperDrop".into(),
            destination: "/mnt/us/documents".into(),
            max_transfer_bytes: 256 * 1024 * 1024,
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
        if !self.destination.is_absolute() || self.max_transfer_bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "destination must be absolute and max_transfer_bytes must be positive",
            ));
        }
        Ok(())
    }
}
