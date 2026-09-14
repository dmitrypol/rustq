use getset::{Getters, Setters};
use serde::Deserialize;
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 1234;
const DEFAULT_PID_FILE: &str = "rustq-server.pid";

#[derive(Debug, Deserialize, Getters, PartialEq, Eq)]
#[serde(default)]
pub struct LoggingConfig {
    #[getset(get = "pub")]
    level: String,
    #[getset(get = "pub")]
    file: Option<String>,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_owned(),
            file: None,
        }
    }
}

#[derive(Debug, Deserialize, Getters, Setters)]
#[serde(default)]
pub struct Config {
    host: String,
    #[getset(set = "pub")]
    port: u16,
    #[getset(get = "pub", set = "pub")]
    unixsocket: Option<PathBuf>,
    #[getset(get = "pub", set = "pub")]
    daemonize: bool,
    #[getset(get = "pub", set = "pub")]
    pid_file: PathBuf,
    #[getset(get = "pub")]
    logging: LoggingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            unixsocket: None,
            daemonize: false,
            pid_file: PathBuf::from(DEFAULT_PID_FILE),
            logging: LoggingConfig::default(),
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
}

#[cfg(test)]
mod tests {
    use super::{Config, DEFAULT_PID_FILE, LoggingConfig};
    use std::fs;
    use std::path::{Path, PathBuf};
    use tempfile::NamedTempFile;

    #[test]
    fn default_config_uses_loopback_address() {
        let config = Config::default();
        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:1234");
        assert!(!config.daemonize());
        assert!(config.unixsocket().is_none());
        assert_eq!(config.pid_file(), Path::new("rustq-server.pid"));
        assert_eq!(*config.logging(), LoggingConfig::default());
    }

    #[test]
    fn loads_custom_toml_values() {
        let file = NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            "host = \"0.0.0.0\"\nport = 4321\nunixsocket = \"/tmp/rustq.sock\"\ndaemonize = true\npid_file = \"custom.pid\"\n[logging]\nlevel = \"debug\"\nfile = \"custom.log\"\n",
        )
        .unwrap();
        let config = Config::load(file.path()).unwrap();
        assert_eq!(config.address().unwrap().to_string(), "0.0.0.0:4321");
        assert!(config.daemonize());
        assert_eq!(
            config.unixsocket().as_deref(),
            Some(Path::new("/tmp/rustq.sock"))
        );
        assert_eq!(config.pid_file(), Path::new("custom.pid"));
        assert_eq!(config.logging().level(), "debug");
        assert_eq!(config.logging().file().as_deref(), Some("custom.log"));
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
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "port = [").unwrap();
        assert!(Config::load(file.path()).is_err());

        let invalid = Config {
            host: "[invalid".to_owned(),
            port: 1234,
            unixsocket: None,
            daemonize: false,
            pid_file: PathBuf::from(DEFAULT_PID_FILE),
            logging: LoggingConfig::default(),
        };
        assert!(invalid.address().is_err());
    }
}
