use clap::Parser;
#[cfg(unix)]
use daemonize2::Daemonize;
use rustq::{Config, respond};
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::str::FromStr;
use std::thread;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

const STARTUP_BANNER: &str = r"  ____            ___
 |  _ \ _   _ ___/ _ \ _   _  ___
 | |_) | | | / __| | | | | | |/ _ \
 |  _ <| |_| \__ \ |_| | |_| |  __/
|_| \_\__,_|___/\__\_\__,_|\___|";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Display for LogLevel {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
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

#[derive(Debug, Parser, PartialEq, Eq)]
#[command(name = "rustq-server")]
struct Args {
    #[arg(short = 'c', long = "config", default_value = "config.toml")]
    config_path: String,

    #[arg(short = 'p', long)]
    port: Option<u16>,

    #[arg(short = 'l', long)]
    log_level: Option<LogLevel>,

    #[arg(short = 'f', long, value_name = "PATH")]
    log_file: Option<String>,

    #[arg(short = 'd', long, value_name = "BOOL")]
    daemonize: Option<bool>,

    #[arg(short = 'P', long, value_name = "PATH")]
    pid_file: Option<String>,

    #[arg(short = 'u', long, value_name = "PATH")]
    unixsocket: Option<PathBuf>,
}

struct PidFileGuard {
    path: PathBuf,
}

impl Drop for PidFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    run_server(
        &args.config_path,
        args.port,
        args.log_level,
        args.log_file,
        args.daemonize,
        args.pid_file,
        args.unixsocket,
    )
}

fn run_server(
    config_path: &str,
    port_override: Option<u16>,
    log_level_override: Option<LogLevel>,
    log_file_override: Option<String>,
    daemonize_override: Option<bool>,
    pid_file_override: Option<String>,
    unixsocket_override: Option<PathBuf>,
) -> io::Result<()> {
    let mut config = Config::load(config_path)?;
    if let Some(port) = port_override {
        config.set_port(port);
    }
    if let Some(daemonize) = daemonize_override {
        config.set_daemonize(daemonize);
    }
    if let Some(pid_file) = pid_file_override {
        config.set_pid_file(pid_file.into());
    }
    if let Some(unixsocket) = unixsocket_override {
        config.set_unixsocket(Some(unixsocket));
    }
    let _pid_file = daemonize(&config)?;
    let log_level = log_level_override.unwrap_or(config.logging().level().parse()?);
    let log_file = log_file_override.or_else(|| config.logging().file().as_ref().cloned());
    init_tracing(log_level, log_file.as_deref())?;
    let listener = TcpListener::bind(config.address()?)?;
    #[cfg(unix)]
    let _unixsocket = config
        .unixsocket()
        .as_ref()
        .map(|path| bind_unixsocket(path))
        .transpose()?;
    if config.logging().file().is_none() {
        println!("{STARTUP_BANNER}");
        io::stdout().flush()?;
    }
    info!(address = %listener.local_addr()?, "rustq-server listening");

    #[cfg(unix)]
    if let Some(unix_listener) = _unixsocket {
        thread::spawn(move || {
            if let Err(error) = serve_connections(unix_listener.incoming()) {
                error!(%error, "unix socket listener failed");
            }
        });
    }

    serve_connections(listener.incoming())
}

#[cfg(unix)]
fn bind_unixsocket(path: &PathBuf) -> io::Result<UnixListener> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    UnixListener::bind(path)
}

fn daemonize(config: &Config) -> io::Result<Option<PidFileGuard>> {
    if !config.daemonize() {
        return Ok(None);
    }

    #[cfg(not(unix))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "daemon mode is only supported on Unix platforms",
    ));

    #[cfg(unix)]
    {
        let pid_path = config.pid_file().clone();
        let working_directory = std::env::current_dir()?;
        unsafe {
            Daemonize::new()
                .pid_file(&pid_path)
                .working_directory(working_directory)
                .start()
        }
        .map_err(|error| io::Error::other(error.to_string()))?;

        Ok(Some(PidFileGuard { path: pid_path }))
    }
}

fn init_tracing(level: LogLevel, file_path: Option<&str>) -> io::Result<()> {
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

trait ClientStream: Read + Write + Send + Sized + 'static {
    fn try_clone(&self) -> io::Result<Self>;
}

impl ClientStream for TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        TcpStream::try_clone(self)
    }
}

#[cfg(unix)]
impl ClientStream for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }
}

fn serve_connections<I, S>(streams: I) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<S>>,
    S: ClientStream,
{
    for stream in streams {
        match stream {
            Ok(stream) => {
                thread::spawn(|| {
                    if let Err(error) = handle_client(stream) {
                        error!(%error, "client connection failed");
                    }
                });
            }
            Err(error) => warn!(%error, "failed to accept client"),
        }
    }
    Ok(())
}

fn handle_client<S: ClientStream>(mut stream: S) -> io::Result<()> {
    let reader_stream = stream.try_clone()?;
    let reader = BufReader::new(reader_stream);
    for line in reader.lines() {
        let line = line?;
        if let Some(response) = respond(&line) {
            writeln!(stream, "{response}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        Args, Config, LogLevel, PidFileGuard, daemonize, handle_client, init_tracing, run_server,
        serve_connections,
    };
    use clap::Parser;
    use rstest::rstest;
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
            serve_connections(vec![Ok(stream)])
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
        assert!(serve_connections(errors).is_ok());
    }

    #[test]
    fn handles_client_requests_directly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream)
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
                port: Some(4321),
                log_level: Some(LogLevel::Debug),
                daemonize: None,
                pid_file: None,
                log_file: None,
                unixsocket: None,
            }
        );
        let args = Args::try_parse_from(["rustq-server", "-u", "/tmp/rustq.sock"]).unwrap();
        assert_eq!(args.unixsocket, Some(PathBuf::from("/tmp/rustq.sock")));
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned(), "-p4321".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: Some(4321),
                log_level: None,
                daemonize: None,
                pid_file: None,
                log_file: None,
                unixsocket: None,
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: None,
                log_level: None,
                daemonize: None,
                pid_file: None,
                log_file: None,
                unixsocket: None,
            }
        );
    }

    #[rstest]
    #[case(true)]
    #[case(false)]
    fn parses_daemonize_override(#[case] enabled: bool) {
        let value = format!("-d{enabled}");
        let args = Args::try_parse_from(["rustq-server", &value]).unwrap();
        assert_eq!(args.daemonize, Some(enabled));
    }

    #[test]
    fn parses_pid_file_override() {
        let args = Args::try_parse_from(["rustq-server", "-P", "override.pid"]).unwrap();
        assert_eq!(args.pid_file.as_deref(), Some("override.pid"));
    }

    #[test]
    fn parses_log_file_override() {
        let args = Args::try_parse_from(["rustq-server", "-f", "override.log"]).unwrap();
        assert_eq!(args.log_file.as_deref(), Some("override.log"));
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
    fn does_not_daemonize_when_disabled() {
        let config = Config::default();
        assert!(daemonize(&config).unwrap().is_none());
    }

    #[test]
    fn rejects_log_file_path_that_is_not_a_file() {
        let directory = tempdir().unwrap();
        assert!(init_tracing(LogLevel::Info, Some(directory.path().to_str().unwrap())).is_err());
    }

    #[test]
    fn reports_missing_config_before_starting_server() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("missing.toml");
        assert!(run_server(path.to_str().unwrap(), None, None, None, None, None, None).is_err());
    }

    #[test]
    fn rejects_invalid_configured_log_level() {
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "[logging]\nlevel = \"verbose\"\n").unwrap();

        let result = run_server(
            file.path().to_str().unwrap(),
            None,
            None,
            None,
            None,
            None,
            None,
        );

        assert!(result.is_err());
    }

    #[test]
    fn applies_overrides_before_rejecting_invalid_address() {
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), "host = \"[invalid\"\n").unwrap();

        let result = run_server(
            file.path().to_str().unwrap(),
            Some(4321),
            Some(LogLevel::Info),
            None,
            Some(false),
            Some("override.pid".to_owned()),
            None,
        );

        assert!(result.is_err());
    }

    #[test]
    fn removes_pid_file_when_guard_is_dropped() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("rustq-server.pid");
        fs::write(&path, "1234\n").unwrap();
        {
            let _guard = PidFileGuard { path: path.clone() };
            assert!(path.exists());
        }
        assert!(!path.exists());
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
