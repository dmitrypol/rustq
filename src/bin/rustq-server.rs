use clap::Parser;
use rustq::{Config, respond};
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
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
    #[arg(default_value = "config.toml")]
    config_path: String,

    #[arg(long)]
    port: Option<u16>,

    #[arg(long)]
    log_level: Option<LogLevel>,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    run_server(&args.config_path, args.port, args.log_level)
}

fn run_server(
    config_path: &str,
    port_override: Option<u16>,
    log_level_override: Option<LogLevel>,
) -> io::Result<()> {
    let mut config = Config::load(config_path)?;
    if let Some(port) = port_override {
        config.set_port(port);
    }
    let log_level = log_level_override.unwrap_or(config.logging().level().parse()?);
    init_tracing(log_level, config.logging().file().as_deref())?;
    let listener = TcpListener::bind(config.address()?)?;
    if config.logging().file().is_none() {
        println!("{STARTUP_BANNER}");
        io::stdout().flush()?;
    }
    info!(address = %listener.local_addr()?, "rustq-server listening");

    serve_connections(listener.incoming())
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

fn serve_connections<I>(streams: I) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<TcpStream>>,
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

fn handle_client(mut stream: TcpStream) -> io::Result<()> {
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
    use super::{Args, LogLevel, serve_connections};
    use clap::Parser;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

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

        assert!(serve_connections(vec![Err(std::io::Error::other("accept failed"))]).is_ok());
    }

    #[test]
    fn parses_config_and_port_arguments() {
        assert_eq!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "custom.toml".to_owned(),
                "--port".to_owned(),
                "4321".to_owned(),
                "--log-level".to_owned(),
                "debug".to_owned()
            ])
            .unwrap(),
            Args {
                config_path: "custom.toml".to_owned(),
                port: Some(4321),
                log_level: Some(LogLevel::Debug),
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned(), "--port=4321".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: Some(4321),
                log_level: None,
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: None,
                log_level: None,
            }
        );
    }

    #[test]
    fn rejects_invalid_arguments() {
        assert!(Args::try_parse_from(["rustq-server".to_owned(), "--port".to_owned()]).is_err());
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "--port".to_owned(),
                "bad".to_owned()
            ])
            .is_err()
        );
        assert!(Args::try_parse_from(["rustq-server".to_owned(), "--unknown".to_owned()]).is_err());
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "one.toml".to_owned(),
                "two.toml".to_owned()
            ])
            .is_err()
        );
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "--port".to_owned(),
                "65536".to_owned()
            ])
            .is_err()
        );
    }

    #[test]
    fn parses_configured_log_levels() {
        assert_eq!("info".parse::<LogLevel>().unwrap(), LogLevel::Info);
        assert_eq!("warn".parse::<LogLevel>().unwrap(), LogLevel::Warn);
        assert!("verbose".parse::<LogLevel>().is_err());
        assert_eq!(LogLevel::Debug.to_string(), "debug");
    }
}
