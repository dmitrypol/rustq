use serde::Deserialize;
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::Path;

const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 1234;

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Config {
    host: String,
    port: u16,
    logging: LoggingConfig,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct LoggingConfig {
    level: String,
    file: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            logging: LoggingConfig::default(),
        }
    }
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_owned(),
            file: None,
        }
    }
}

impl Config {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        toml::from_str(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    pub fn address(&self) -> io::Result<SocketAddr> {
        format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
    }

    pub fn set_port(&mut self, port: u16) {
        self.port = port;
    }

    pub fn log_level(&self) -> &str {
        &self.logging.level
    }

    pub fn log_file(&self) -> Option<&str> {
        self.logging.file.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, LoggingConfig};
    use std::fs;

    #[test]
    fn default_config_uses_loopback_address() {
        let config = Config::default();
        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:1234");
        assert_eq!(config.logging, LoggingConfig::default());
    }

    #[test]
    fn loads_custom_toml_values() {
        let path = std::env::temp_dir().join(format!("rustq-config-{}.toml", std::process::id()));
        fs::write(
            &path,
            "host = \"0.0.0.0\"\nport = 4321\n[logging]\nlevel = \"debug\"\nfile = \"custom.log\"\n",
        )
        .unwrap();
        let config = Config::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(config.address().unwrap().to_string(), "0.0.0.0:4321");
        assert_eq!(config.logging.level, "debug");
        assert_eq!(config.logging.file.as_deref(), Some("custom.log"));
    }

    #[test]
    fn overrides_port() {
        let mut config = Config::default();
        config.set_port(5678);
        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:5678");
    }

    #[test]
    fn reports_file_toml_and_address_errors() {
        assert!(Config::load("missing-config.toml").is_err());
        let path = std::env::temp_dir().join(format!("rustq-invalid-{}.toml", std::process::id()));
        fs::write(&path, "port = [").unwrap();
        assert!(Config::load(&path).is_err());
        fs::remove_file(path).unwrap();

        let invalid = Config {
            host: "[invalid".to_owned(),
            port: 1234,
            logging: LoggingConfig::default(),
        };
        assert!(invalid.address().is_err());
    }
}
