use clap::ValueEnum;
use getset::{Getters, Setters};
use serde::Deserialize;
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 1234;
pub const DEFAULT_MAXCLIENTS: u64 = 1000;
pub const DEFAULT_MONITOR_HOST: &str = "127.0.0.1";
pub const DEFAULT_MONITOR_PORT: u16 = 8080;
const DEFAULT_PID_FILE: &str = "rustq-server.pid";

#[derive(Debug, Deserialize, Getters, Setters, PartialEq, Eq)]
#[serde(default)]
pub struct ConnectionConfig {
    #[getset(get = "pub", set = "pub")]
    host: String,
    #[getset(get = "pub", set = "pub")]
    port: u16,
    #[getset(get = "pub", set = "pub")]
    maxclients: u64,
    #[getset(get = "pub", set = "pub")]
    unixsocket: Option<PathBuf>,
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            maxclients: DEFAULT_MAXCLIENTS,
            unixsocket: None,
        }
    }
}

impl ConnectionConfig {
    pub fn address(&self) -> io::Result<SocketAddr> {
        format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl std::fmt::Display for LogLevel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        })
    }
}

impl FromStr for LogLevel {
    type Err = io::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "trace" => Ok(Self::Trace),
            "debug" => Ok(Self::Debug),
            "info" => Ok(Self::Info),
            "warn" => Ok(Self::Warn),
            "error" => Ok(Self::Error),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid log level: {value}"),
            )),
        }
    }
}

#[derive(Debug, Deserialize, Getters, Setters, PartialEq, Eq)]
#[serde(default)]
pub struct LoggingConfig {
    #[getset(get = "pub", set = "pub")]
    level: LogLevel,
    #[getset(get = "pub", set = "pub")]
    file: Option<PathBuf>,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            file: None,
        }
    }
}

#[derive(Debug, Deserialize, Getters, Setters, PartialEq, Eq)]
#[serde(default)]
pub struct DaemonConfig {
    #[serde(rename = "daemonize")]
    #[getset(get = "pub", set = "pub")]
    enabled: bool,
    #[getset(get = "pub", set = "pub")]
    pid_file: PathBuf,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            pid_file: PathBuf::from(DEFAULT_PID_FILE),
        }
    }
}

#[derive(Debug, Deserialize, Getters, Setters, PartialEq, Eq)]
#[serde(default)]
pub struct MonitorConfig {
    #[getset(get = "pub", set = "pub")]
    host: String,
    #[getset(get = "pub", set = "pub")]
    port: u16,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_MONITOR_HOST.to_owned(),
            port: DEFAULT_MONITOR_PORT,
        }
    }
}

impl MonitorConfig {
    pub fn address(&self) -> io::Result<SocketAddr> {
        format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
    }
}

#[derive(Debug, Deserialize, Getters, Setters)]
#[serde(default)]
pub struct Config {
    #[serde(flatten)]
    connection: ConnectionConfig,
    #[serde(flatten)]
    daemon: DaemonConfig,
    monitor: MonitorConfig,
    #[getset(get = "pub")]
    logging: LoggingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            connection: ConnectionConfig::default(),
            daemon: DaemonConfig::default(),
            monitor: MonitorConfig::default(),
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
        self.connection.address()
    }

    pub fn connection(&self) -> &ConnectionConfig {
        &self.connection
    }

    pub fn connection_mut(&mut self) -> &mut ConnectionConfig {
        &mut self.connection
    }

    pub fn daemon(&self) -> &DaemonConfig {
        &self.daemon
    }

    pub fn daemon_mut(&mut self) -> &mut DaemonConfig {
        &mut self.daemon
    }

    pub fn monitor(&self) -> &MonitorConfig {
        &self.monitor
    }

    pub fn monitor_mut(&mut self) -> &mut MonitorConfig {
        &mut self.monitor
    }

    pub fn logging_mut(&mut self) -> &mut LoggingConfig {
        &mut self.logging
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Config, ConnectionConfig, DEFAULT_MAXCLIENTS, DaemonConfig, LogLevel, LoggingConfig,
        MonitorConfig,
    };
    use std::fs;
    use std::path::Path;
    use tempfile::NamedTempFile;

    #[test]
    fn default_config_uses_loopback_address() {
        let config = Config::default();
        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:1234");
        assert_eq!(config.monitor().host(), "127.0.0.1");
        assert_eq!(*config.monitor().port(), 8080);
        assert_eq!(*config.connection().maxclients(), 1000);
        assert!(!config.daemon().enabled());
        assert!(config.connection().unixsocket().is_none());
        assert_eq!(config.daemon().pid_file(), Path::new("rustq-server.pid"));
        assert_eq!(*config.logging(), LoggingConfig::default());
    }

    #[test]
    fn loads_custom_toml_values() {
        let file = NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            "host = \"0.0.0.0\"\nport = 4321\nunixsocket = \"/tmp/rustq.sock\"\nmaxclients = 42\ndaemonize = true\npid_file = \"custom.pid\"\n[monitor]\nhost = \"127.0.0.1\"\nport = 9090\n[logging]\nlevel = \"debug\"\nfile = \"custom.log\"\n",
        )
        .unwrap();
        let config = Config::load(file.path()).unwrap();
        assert_eq!(config.address().unwrap().to_string(), "0.0.0.0:4321");
        assert_eq!(*config.connection().maxclients(), 42);
        assert_eq!(config.monitor().host(), "127.0.0.1");
        assert_eq!(*config.monitor().port(), 9090);
        assert!(config.daemon().enabled());
        assert_eq!(
            config.connection().unixsocket().as_deref(),
            Some(Path::new("/tmp/rustq.sock"))
        );
        assert_eq!(config.daemon().pid_file(), Path::new("custom.pid"));
        assert_eq!(*config.logging().level(), LogLevel::Debug);
        assert_eq!(
            config.logging().file().as_deref(),
            Some(Path::new("custom.log"))
        );
    }

    #[test]
    fn overrides_port() {
        let mut config = Config::default();
        config.connection_mut().set_port(5678);
        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:5678");
    }

    #[test]
    fn reports_file_toml_and_address_errors() {
        assert!(Config::load("missing-config.toml").is_err());
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "port = [").unwrap();
        assert!(Config::load(file.path()).is_err());

        let invalid = Config {
            connection: ConnectionConfig {
                host: "[invalid".to_owned(),
                port: 1234,
                maxclients: DEFAULT_MAXCLIENTS,
                unixsocket: None,
            },
            daemon: DaemonConfig::default(),
            monitor: MonitorConfig::default(),
            logging: LoggingConfig::default(),
        };
        assert!(invalid.address().is_err());
    }
}
