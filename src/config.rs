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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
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
}

#[cfg(test)]
mod tests {
    use super::Config;
    use std::fs;

    #[test]
    fn default_config_uses_loopback_address() {
        assert_eq!(
            Config::default().address().unwrap().to_string(),
            "127.0.0.1:1234"
        );
    }

    #[test]
    fn loads_custom_toml_values() {
        let path = std::env::temp_dir().join(format!("rustq-config-{}.toml", std::process::id()));
        fs::write(&path, "host = \"0.0.0.0\"\nport = 4321\n").unwrap();
        let config = Config::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(config.address().unwrap().to_string(), "0.0.0.0:4321");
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
        };
        assert!(invalid.address().is_err());
    }
}
