use clap::Parser;
use rustq::{
    Config, LogLevel,
    args::{ConnectionArgs, DaemonArgs, LoggingArgs, MonitorArgs, ServerOverrides},
};
use std::fs::File;
use std::io::{self, Write};
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::thread;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[path = "rustq-server/connection.rs"]
mod connection;
#[path = "rustq-server/daemon.rs"]
mod daemon;
#[path = "rustq-server/monitor.rs"]
mod monitor;

use connection::{ConnectionLimiter, ShutdownToken, serve_connections_with_limit};
use daemon::daemonize;
const STARTUP_BANNER: &str = r"  ____            ___
 |  _ \ _   _ ___/ _ \ _   _  ___
 | |_) | | | / __| | | | | | |/ _ \
 |  _ <| |_| \__ \ |_| | |_| |  __/
|_| \_\__,_|___/\__\_\__,_|\___|";

#[derive(Debug, Parser, PartialEq, Eq)]
#[command(name = "rustq-server")]
struct Args {
    #[arg(short = 'c', long = "config", default_value = "config.toml")]
    config_path: String,

    #[command(flatten)]
    connection: ConnectionArgs,

    #[command(flatten)]
    logging: LoggingArgs,

    #[command(flatten)]
    daemon: DaemonArgs,

    #[command(flatten)]
    monitor: MonitorArgs,

    #[arg(long = "maxclients", value_name = "N")]
    maxclients: Option<u64>,
}

fn main() -> io::Result<()> {
    let Args {
        config_path,
        connection,
        logging,
        daemon,
        maxclients,
        monitor,
    } = Args::parse();
    run_server(
        &config_path,
        ServerOverrides {
            connection,
            maxclients,
            monitor,
            logging,
            daemon,
        },
    )
}

fn run_server(config_path: &str, overrides: ServerOverrides) -> io::Result<()> {
    let mut config = Config::load(config_path)?;
    overrides.apply_to(&mut config);
    rustq::stats::Stats::initialize();
    let _pid_file = daemonize(&config)?;
    init_tracing(
        *config.logging().level(),
        config.logging().file().as_deref(),
    )?;
    let listener = TcpListener::bind(config.address()?)?;
    listener.set_nonblocking(true)?;
    let monitor_listener = TcpListener::bind(config.monitor().address()?)?;
    monitor_listener.set_nonblocking(true)?;
    #[cfg(unix)]
    let _unixsocket = config
        .connection()
        .unixsocket()
        .as_ref()
        .map(|path| bind_unixsocket(path))
        .transpose()?;
    #[cfg(unix)]
    if let Some(unix_listener) = &_unixsocket {
        unix_listener.set_nonblocking(true)?;
    }
    if config.logging().file().is_none() {
        println!("{STARTUP_BANNER}");
        io::stdout().flush()?;
    }
    info!(address = %listener.local_addr()?, "rustq-server listening");

    let shutdown = ShutdownToken::default();
    let limiter = ConnectionLimiter::new(*config.connection().maxclients());
    let monitor_shutdown = shutdown.clone();
    let monitor_server =
        thread::spawn(move || monitor::serve_monitor(monitor_listener, monitor_shutdown));

    #[cfg(unix)]
    let unix_server = _unixsocket.map(|unix_listener| {
        let unix_shutdown = shutdown.clone();
        let unix_limiter = limiter.clone();
        thread::spawn(move || {
            serve_connections_with_limit(unix_listener.incoming(), unix_shutdown, unix_limiter)
        })
    });

    let tcp_result = serve_connections_with_limit(listener.incoming(), shutdown, limiter);

    monitor_server
        .join()
        .map_err(|_| io::Error::other("monitor listener thread panicked"))??;

    #[cfg(unix)]
    if let Some(unix_server) = unix_server {
        unix_server
            .join()
            .map_err(|_| io::Error::other("unix socket listener thread panicked"))??;
    }

    tcp_result
}

#[cfg(unix)]
fn bind_unixsocket(path: &Path) -> io::Result<UnixListener> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    UnixListener::bind(path)
}

fn init_tracing(level: LogLevel, file_path: Option<&Path>) -> io::Result<()> {
    let filter = EnvFilter::try_new(level.to_string())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    match file_path {
        None => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .try_init()
            .map_err(|error| io::Error::other(error.to_string())),
        Some(path) => {
            let file = File::create(path)?;
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(file)
                .try_init()
                .map_err(|error| io::Error::other(error.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::connection::{ShutdownToken, handle_client, serve_connections};
    use super::{Args, LogLevel, init_tracing, run_server};
    use clap::Parser;
    use rstest::rstest;
    use rustq::args::{ConnectionArgs, DaemonArgs, LoggingArgs, MonitorArgs, ServerOverrides};
    use std::fs;
    use std::io::{self, BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::thread;
    use tempfile::{NamedTempFile, tempdir};

    #[test]
    fn serves_requests_and_handles_accept_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_connections(vec![Ok(stream)], ShutdownToken::default())
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"PING\nNOPE\n").unwrap();
        let mut reader = BufReader::new(client);
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "PONG\n");
        response.clear();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "ERR unknown request\n");
        drop(reader);
        assert!(server.join().unwrap().is_ok());

        let errors: Vec<io::Result<TcpStream>> = vec![Err(io::Error::other("accept failed"))];
        assert!(serve_connections(errors, ShutdownToken::default()).is_ok());
    }

    #[test]
    fn handles_client_requests_directly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream, ShutdownToken::default())
        });

        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"PING\nNOPE\n").unwrap();
        let mut reader = BufReader::new(client);
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "PONG\n");
        response.clear();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "ERR unknown request\n");
        drop(reader);
        assert!(server.join().unwrap().is_ok());
    }

    #[test]
    fn parses_config_and_port_arguments() {
        assert_eq!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "-c".to_owned(),
                "custom.toml".to_owned(),
                "-p".to_owned(),
                "4321".to_owned(),
                "-l".to_owned(),
                "debug".to_owned()
            ])
            .unwrap(),
            Args {
                config_path: "custom.toml".to_owned(),
                connection: ConnectionArgs {
                    port: Some(4321),
                    unixsocket: None,
                },
                maxclients: None,
                monitor: MonitorArgs::default(),
                logging: LoggingArgs {
                    level: Some(LogLevel::Debug),
                    file: None,
                },
                daemon: DaemonArgs::default(),
            }
        );
        let args = Args::try_parse_from(["rustq-server", "-u", "/tmp/rustq.sock"]).unwrap();
        assert_eq!(
            args.connection.unixsocket,
            Some(PathBuf::from("/tmp/rustq.sock"))
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned(), "-p4321".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                connection: ConnectionArgs {
                    port: Some(4321),
                    unixsocket: None,
                },
                maxclients: None,
                monitor: MonitorArgs::default(),
                logging: LoggingArgs::default(),
                daemon: DaemonArgs::default(),
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                connection: ConnectionArgs::default(),
                maxclients: None,
                monitor: MonitorArgs::default(),
                logging: LoggingArgs::default(),
                daemon: DaemonArgs::default(),
            }
        );
        let args = Args::try_parse_from(["rustq-server", "--maxclients", "42"]).unwrap();
        assert_eq!(args.maxclients, Some(42));
    }

    #[rstest]
    #[case(true)]
    #[case(false)]
    fn parses_daemonize_override(#[case] enabled: bool) {
        let value = format!("-d{enabled}");
        let args = Args::try_parse_from(["rustq-server", &value]).unwrap();
        assert_eq!(args.daemon.enabled, Some(enabled));
    }

    #[test]
    fn parses_pid_file_override() {
        let args = Args::try_parse_from(["rustq-server", "-P", "override.pid"]).unwrap();
        assert_eq!(
            args.daemon.pid_file.as_deref(),
            Some(std::path::Path::new("override.pid"))
        );
    }

    #[test]
    fn parses_log_file_override() {
        let args = Args::try_parse_from(["rustq-server", "-f", "override.log"]).unwrap();
        assert_eq!(
            args.logging.file.as_deref(),
            Some(std::path::Path::new("override.log"))
        );
    }

    #[rstest]
    #[case(&["rustq-server", "--port"])]
    #[case(&["rustq-server", "--port", "bad"])]
    #[case(&["rustq-server", "--unknown"])]
    #[case(&["rustq-server", "one.toml", "two.toml"])]
    #[case(&["rustq-server", "--port", "65536"])]
    fn rejects_invalid_arguments(#[case] arguments: &[&str]) {
        assert!(Args::try_parse_from(arguments).is_err());
    }

    #[rstest]
    #[case("trace", LogLevel::Trace)]
    #[case("debug", LogLevel::Debug)]
    #[case("info", LogLevel::Info)]
    #[case("warn", LogLevel::Warn)]
    #[case("error", LogLevel::Error)]
    fn parses_and_formats_configured_log_levels(#[case] name: &str, #[case] expected: LogLevel) {
        assert_eq!(name.parse::<LogLevel>().unwrap(), expected);
        assert_eq!(expected.to_string(), name);
    }

    #[test]
    fn rejects_invalid_log_level() {
        assert!("verbose".parse::<LogLevel>().is_err());
    }

    #[test]
    fn rejects_log_file_path_that_is_not_a_file() {
        let directory = tempdir().unwrap();
        assert!(init_tracing(LogLevel::Info, Some(directory.path())).is_err());
    }

    #[test]
    fn reports_missing_config_before_starting_server() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("missing.toml");
        assert!(run_server(path.to_str().unwrap(), ServerOverrides::default()).is_err());
    }

    #[test]
    fn rejects_invalid_configured_log_level() {
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "[logging]\nlevel = \"verbose\"\n").unwrap();

        let result = run_server(file.path().to_str().unwrap(), ServerOverrides::default());

        assert!(result.is_err());
    }

    #[test]
    fn applies_overrides_before_rejecting_invalid_address() {
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "host = \"[invalid\"\n").unwrap();

        let result = run_server(
            file.path().to_str().unwrap(),
            ServerOverrides {
                connection: ConnectionArgs {
                    port: Some(4321),
                    unixsocket: None,
                },
                maxclients: None,
                monitor: MonitorArgs::default(),
                logging: LoggingArgs {
                    level: Some(LogLevel::Info),
                    file: None,
                },
                daemon: DaemonArgs {
                    enabled: Some(false),
                    pid_file: Some("override.pid".into()),
                },
            },
        );

        assert!(result.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn removes_stale_unix_socket_before_binding() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("rustq.sock");
        fs::write(&path, "stale socket").unwrap();

        let listener = super::bind_unixsocket(&path).unwrap();

        assert!(path.exists());
        drop(listener);
    }
}
