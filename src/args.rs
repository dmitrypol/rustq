use crate::{Config, ConnectionConfig, LogLevel};
use clap::Args;
use std::path::PathBuf;

#[derive(Args, Debug, Default, PartialEq, Eq)]
pub struct ConnectionArgs {
    #[arg(short = 'p', long)]
    pub port: Option<u16>,

    #[arg(short = 'u', long, value_name = "PATH")]
    pub unixsocket: Option<PathBuf>,
}

impl ConnectionArgs {
    pub fn apply_to(&self, connection: &mut ConnectionConfig) {
        if let Some(port) = self.port {
            connection.set_port(port);
        }
        if let Some(unixsocket) = &self.unixsocket {
            connection.set_unixsocket(Some(unixsocket.clone()));
        }
    }
}

#[derive(Args, Debug, Default, PartialEq, Eq)]
pub struct LoggingArgs {
    #[arg(short = 'l', long = "log-level")]
    pub level: Option<LogLevel>,

    #[arg(short = 'f', long = "log-file", value_name = "PATH")]
    pub file: Option<PathBuf>,
}

#[derive(Args, Debug, Default, PartialEq, Eq)]
pub struct DaemonArgs {
    #[arg(short = 'd', long = "daemonize", value_name = "BOOL")]
    pub enabled: Option<bool>,

    #[arg(short = 'P', long, value_name = "PATH")]
    pub pid_file: Option<PathBuf>,
}

#[derive(Args, Debug, Default, PartialEq, Eq)]
pub struct MonitorArgs {
    #[arg(long = "monitor-host")]
    pub monitor_host: Option<String>,

    #[arg(long = "monitor-port")]
    pub monitor_port: Option<u16>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ServerOverrides {
    pub connection: ConnectionArgs,
    pub maxclients: Option<u64>,
    pub monitor: MonitorArgs,
    pub logging: LoggingArgs,
    pub daemon: DaemonArgs,
}

impl ServerOverrides {
    /// Applies only explicitly supplied command-line values, preserving values loaded from TOML
    /// for every omitted option.
    pub fn apply_to(&self, config: &mut Config) {
        self.connection.apply_to(config.connection_mut());
        if let Some(maxclients) = self.maxclients {
            config.connection_mut().set_maxclients(maxclients);
        }
        if let Some(host) = &self.monitor.monitor_host {
            config.monitor_mut().set_host(host.clone());
        }
        if let Some(port) = self.monitor.monitor_port {
            config.monitor_mut().set_port(port);
        }
        if let Some(level) = self.logging.level {
            config.logging_mut().set_level(level);
        }
        if let Some(file) = &self.logging.file {
            config.logging_mut().set_file(Some(file.clone()));
        }
        if let Some(enabled) = self.daemon.enabled {
            config.daemon_mut().set_enabled(enabled);
        }
        if let Some(pid_file) = &self.daemon.pid_file {
            config.daemon_mut().set_pid_file(pid_file.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::{ConnectionArgs, DaemonArgs, LoggingArgs, MonitorArgs, ServerOverrides};
    use crate::{Config, ConnectionConfig, LogLevel};

    #[derive(Parser)]
    struct TestArgs {
        #[command(flatten)]
        connection: ConnectionArgs,
    }

    #[test]
    fn parses_shared_connection_options() {
        let args =
            TestArgs::parse_from(["test", "--port", "4321", "--unixsocket", "/tmp/rustq.sock"]);

        assert_eq!(args.connection.port, Some(4321));
        assert_eq!(
            args.connection.unixsocket.as_deref(),
            Some(std::path::Path::new("/tmp/rustq.sock"))
        );
    }

    #[test]
    fn parses_monitor_options() {
        #[derive(clap::Parser)]
        struct TestMonitorArgs {
            #[command(flatten)]
            monitor: MonitorArgs,
        }

        let args = TestMonitorArgs::parse_from([
            "test",
            "--monitor-host",
            "0.0.0.0",
            "--monitor-port",
            "9090",
        ]);

        assert_eq!(args.monitor.monitor_host.as_deref(), Some("0.0.0.0"));
        assert_eq!(args.monitor.monitor_port, Some(9090));
    }

    #[test]
    fn applies_only_supplied_connection_overrides() {
        let args = ConnectionArgs {
            port: Some(4321),
            unixsocket: None,
        };
        let mut connection = ConnectionConfig::default();

        args.apply_to(&mut connection);

        assert_eq!(connection.address().unwrap().to_string(), "127.0.0.1:4321");
        assert!(connection.unixsocket().is_none());
    }

    #[test]
    fn applies_maxclients_override() {
        let overrides = ServerOverrides {
            connection: ConnectionArgs::default(),
            maxclients: Some(42),
            monitor: MonitorArgs::default(),
            logging: LoggingArgs::default(),
            daemon: DaemonArgs::default(),
        };
        let mut config = Config::default();

        overrides.apply_to(&mut config);

        assert_eq!(*config.connection().maxclients(), 42);
    }

    #[test]
    fn applies_grouped_server_overrides() {
        let overrides = ServerOverrides {
            connection: ConnectionArgs {
                port: Some(4321),
                unixsocket: None,
            },
            maxclients: None,
            monitor: MonitorArgs {
                monitor_host: Some("0.0.0.0".to_owned()),
                monitor_port: Some(9090),
            },
            logging: LoggingArgs {
                level: Some(LogLevel::Debug),
                file: Some("server.log".into()),
            },
            daemon: DaemonArgs {
                enabled: Some(true),
                pid_file: Some("server.pid".into()),
            },
        };
        let mut config = Config::default();

        overrides.apply_to(&mut config);

        assert_eq!(config.address().unwrap().to_string(), "127.0.0.1:4321");
        assert_eq!(config.monitor().host(), "0.0.0.0");
        assert_eq!(*config.monitor().port(), 9090);
        assert_eq!(*config.logging().level(), LogLevel::Debug);
        assert_eq!(
            config.logging().file().as_deref(),
            Some(std::path::Path::new("server.log"))
        );
        assert!(config.daemon().enabled());
        assert_eq!(
            config.daemon().pid_file(),
            std::path::Path::new("server.pid")
        );
    }
}
