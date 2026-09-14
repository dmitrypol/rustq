use clap::Parser;
use rustq::PONG_RESPONSE;
use rustyline::{Editor, error::ReadlineError, history::DefaultHistory};
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

const HISTORY_FILE: &str = ".rustq_history";

#[derive(Debug, Parser)]
#[command(name = "rustq-cli")]
struct Args {
    #[arg(short = 'H', long, default_value = "127.0.0.1")]
    host: String,

    #[arg(short = 'p', long, default_value_t = 1234)]
    port: u16,

    #[arg(short = 'u', long, value_name = "PATH")]
    unixsocket: Option<PathBuf>,

    #[arg(value_name = "COMMAND", num_args = 1..)]
    commands: Vec<String>,
}

struct Client<S: ClientConnection> {
    stream: S,
    reader: BufReader<S>,
}

trait ClientConnection: Read + Write {
    fn try_clone(&self) -> io::Result<Self>
    where
        Self: Sized;
}

impl ClientConnection for TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        TcpStream::try_clone(self)
    }
}

#[cfg(unix)]
impl ClientConnection for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }
}

impl<S: ClientConnection> Client<S> {
    fn connect(stream: S) -> io::Result<Self> {
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Self { stream, reader })
    }

    fn execute(&mut self, command: &str) -> io::Result<String> {
        let mut request = command.trim_end().to_owned();
        request.push('\n');
        self.stream.write_all(request.as_bytes())?;
        self.stream.flush()?;

        let mut response = String::new();
        if self.reader.read_line(&mut response)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "server closed the connection",
            ));
        }
        if response.trim_end() != PONG_RESPONSE {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                format!("unexpected server response: {response:?}"),
            ));
        }
        Ok(response)
    }
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !args.commands.is_empty() {
        let output = stdout.lock();
        return match args.unixsocket {
            Some(path) => run_unix_commands(&path, &args.commands, output),
            None => {
                let address = format!("{}:{}", args.host, args.port);
                run_commands(&address, &args.commands, output)
            }
        };
    }
    if stdin.is_terminal() {
        return match args.unixsocket {
            Some(path) => run_unix_interactive(&path),
            None => {
                let address = format!("{}:{}", args.host, args.port);
                run_interactive(&address)
            }
        };
    }
    let input = stdin.lock();
    let output = stdout.lock();
    match args.unixsocket {
        Some(path) => run_unix_client(&path, input, output),
        None => {
            let address = format!("{}:{}", args.host, args.port);
            run_client(&address, input, output)
        }
    }
}

fn run_commands<W: Write>(address: &str, commands: &[String], output: W) -> io::Result<()> {
    run_commands_stream(TcpStream::connect(address)?, commands, output)
}

#[cfg(unix)]
fn run_unix_commands<W: Write>(
    path: &std::path::Path,
    commands: &[String],
    output: W,
) -> io::Result<()> {
    run_commands_stream(UnixStream::connect(path)?, commands, output)
}

#[cfg(not(unix))]
fn run_unix_commands<W: Write>(
    _path: &std::path::Path,
    _commands: &[String],
    _output: W,
) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Unix sockets are not supported on this platform",
    ))
}

fn run_commands_stream<S: ClientConnection, W: Write>(
    stream: S,
    commands: &[String],
    mut output: W,
) -> io::Result<()> {
    let mut client = Client::connect(stream)?;
    for command in commands {
        match client.execute(command) {
            Ok(response) => output.write_all(response.as_bytes())?,
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                writeln!(output, "Error: {error}")?
            }
            Err(error) => return Err(error),
        }
    }
    output.flush()
}

fn run_interactive(address: &str) -> io::Result<()> {
    let stdout = io::stdout();
    run_interactive_stream(TcpStream::connect(address)?, address, stdout.lock())
}

#[cfg(unix)]
fn run_unix_interactive(path: &std::path::Path) -> io::Result<()> {
    let prompt = path.display().to_string();
    let stdout = io::stdout();
    run_interactive_stream(UnixStream::connect(path)?, &prompt, stdout.lock())
}

#[cfg(not(unix))]
fn run_unix_interactive(_path: &std::path::Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Unix sockets are not supported on this platform",
    ))
}

fn run_interactive_stream<S: ClientConnection, W: Write>(
    stream: S,
    prompt: &str,
    mut output: W,
) -> io::Result<()> {
    let mut client = Client::connect(stream)?;
    let mut editor = Editor::<(), DefaultHistory>::new()
        .map_err(|error| io::Error::other(format!("could not initialize line editor: {error}")))?;
    let history_file = history_path(&std::env::current_dir()?);
    load_history(&mut editor, &history_file)?;

    let result = loop {
        match editor.readline(&format!("{prompt}> ")) {
            Ok(command) => {
                if command.trim().is_empty() {
                    continue;
                }
                editor
                    .add_history_entry(command.as_str())
                    .map_err(|error| {
                        io::Error::other(format!("could not save history: {error}"))
                    })?;
                if matches!(command.trim(), "exit" | "quit") {
                    break Ok(());
                }
                match client.execute(&command) {
                    Ok(response) => output.write_all(response.as_bytes())?,
                    Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                        writeln!(output, "Error: {error}")?
                    }
                    Err(error) => break Err(error),
                }
                output.flush()?;
            }
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break Ok(()),
            Err(error) => break Err(io::Error::other(format!("readline failed: {error}"))),
        }
    };
    if result.is_ok() {
        save_history(&mut editor, &history_file)?;
    }
    result
}

fn history_path(current_dir: &Path) -> PathBuf {
    current_dir.join(HISTORY_FILE)
}

fn load_history(editor: &mut Editor<(), DefaultHistory>, path: &Path) -> io::Result<()> {
    match editor.load_history(path) {
        Ok(()) => Ok(()),
        Err(ReadlineError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io::Error::other(format!("could not load history: {error}"))),
    }
}

fn save_history(editor: &mut Editor<(), DefaultHistory>, path: &Path) -> io::Result<()> {
    editor
        .save_history(path)
        .map_err(|error| io::Error::other(format!("could not save history: {error}")))
}

fn run_client<R: BufRead, W: Write>(address: &str, input: R, output: W) -> io::Result<()> {
    run_client_stream(TcpStream::connect(address)?, input, output, address)
}

#[cfg(unix)]
fn run_unix_client<R: BufRead, W: Write>(
    path: &std::path::Path,
    input: R,
    output: W,
) -> io::Result<()> {
    run_client_stream(
        UnixStream::connect(path)?,
        input,
        output,
        &path.display().to_string(),
    )
}

#[cfg(not(unix))]
fn run_unix_client<R: BufRead, W: Write>(
    _path: &std::path::Path,
    _input: R,
    _output: W,
) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Unix sockets are not supported on this platform",
    ))
}

fn run_client_stream<S: ClientConnection, R: BufRead, W: Write>(
    stream: S,
    mut input: R,
    mut output: W,
    prompt: &str,
) -> io::Result<()> {
    let mut client = Client::connect(stream)?;
    write!(output, "{prompt}> ")?;
    output.flush()?;
    let mut command = String::new();
    while input.read_line(&mut command)? != 0 {
        if command.trim().is_empty() {
            command.clear();
            continue;
        }
        let response = client.execute(&command)?;
        output.write_all(response.as_bytes())?;
        write!(output, "{prompt}> ")?;
        output.flush()?;
        command.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::run_unix_client;
    use super::{Args, Client, history_path, load_history, run_client, run_commands, save_history};
    use clap::Parser;
    use rstest::rstest;
    use rustyline::{
        Editor,
        history::{DefaultHistory, History},
    };
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread;

    #[test]
    fn history_round_trip_tolerates_missing_file() {
        let workspace = tempfile::tempdir().unwrap();
        let path = history_path(workspace.path());
        let mut editor = Editor::<(), DefaultHistory>::new().unwrap();

        load_history(&mut editor, &path).unwrap();
        editor.add_history_entry("PING").unwrap();
        save_history(&mut editor, &path).unwrap();

        let mut restored = Editor::<(), DefaultHistory>::new().unwrap();
        load_history(&mut restored, &path).unwrap();
        assert_eq!(restored.history().len(), 1);
        assert_eq!(
            restored.history().iter().next().map(String::as_str),
            Some("PING")
        );
    }

    #[test]
    fn uses_the_shared_default_address() {
        let defaults = Args::try_parse_from(["rustq-cli"]).unwrap();
        assert_eq!(defaults.host, "127.0.0.1");
        assert_eq!(defaults.port, 1234);
        assert!(defaults.commands.is_empty());
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--host", "127.0.0.1", "--port", "4321"])
                .unwrap()
                .host,
            "127.0.0.1"
        );
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--port", "4321"])
                .unwrap()
                .port,
            4321
        );
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--unixsocket", "/tmp/rustq.sock"])
                .unwrap()
                .unixsocket,
            Some(PathBuf::from("/tmp/rustq.sock"))
        );
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "ping", "PING SET"])
                .unwrap()
                .commands,
            vec!["ping", "PING SET"]
        );
    }

    #[rstest]
    #[case(b"PONG\n", true)]
    #[case(b"NOPE\n", false)]
    fn validates_server_responses(#[case] response: &'static [u8], #[case] succeeds: bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(response).unwrap();
        });

        let mut output = Vec::new();
        assert_eq!(
            run_client(&address.to_string(), Cursor::new(b"PING\n"), &mut output).is_ok(),
            succeeds
        );
        if succeeds {
            let output = String::from_utf8(output).unwrap();
            let prompt = format!("{address}> ");
            assert!(output.starts_with(&prompt));
            assert!(output.ends_with(&prompt));
            assert!(output.contains("PONG\n"));
        }
        server.join().unwrap();
    }

    #[test]
    fn keeps_connection_open_for_multiple_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            stream.write_all(b"PONG\n").unwrap();
            command.clear();
            reader.read_line(&mut command).unwrap();
            stream.write_all(b"PONG\n").unwrap();
        });

        let mut output = Vec::new();
        run_client(
            &address.to_string(),
            Cursor::new(b"PING\nPING\n"),
            &mut output,
        )
        .unwrap();
        let output = String::from_utf8(output).unwrap();
        let prompt = format!("{address}> ");
        assert!(output.starts_with(&prompt));
        assert!(output.ends_with(&prompt));
        assert_eq!(output.matches("PONG\n").count(), 2);
        server.join().unwrap();
    }

    #[test]
    fn executes_commands_passed_as_arguments() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for _ in 0..2 {
                let mut command = String::new();
                reader.read_line(&mut command).unwrap();
                stream.write_all(b"PONG\n").unwrap();
            }
        });

        let commands = vec!["PING".to_owned(), "ping".to_owned()];
        let mut output = Vec::new();
        run_commands(&address.to_string(), &commands, &mut output).unwrap();
        assert_eq!(output, b"PONG\nPONG\n");
        server.join().unwrap();
    }

    #[test]
    fn client_normalizes_command_terminators() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut command = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut command)
                .unwrap();
            assert_eq!(command, "PING\n");
            stream.write_all(b"PONG\n").unwrap();
        });

        let stream = std::net::TcpStream::connect(address).unwrap();
        let mut client = Client::connect(stream).unwrap();
        assert_eq!(client.execute("PING\n").unwrap(), "PONG\n");
        server.join().unwrap();
    }

    #[test]
    fn command_mode_prints_protocol_errors_and_continues() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for response in [b"ERR unknown request\n".as_slice(), b"PONG\n"] {
                let mut command = String::new();
                reader.read_line(&mut command).unwrap();
                stream.write_all(response).unwrap();
            }
        });

        let commands = vec!["NOPE".to_owned(), "PING".to_owned()];
        let mut output = Vec::new();
        run_commands(&address.to_string(), &commands, &mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "Error: unexpected server response: \"ERR unknown request\\n\"\nPONG\n"
        );
        server.join().unwrap();
    }

    #[test]
    fn client_reports_server_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
        });

        let commands = vec!["PING".to_owned()];
        let error = run_commands(&address.to_string(), &commands, Vec::new()).unwrap_err();
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
        ));
        server.join().unwrap();
    }

    #[test]
    fn reports_connection_failure() {
        assert!(run_client("127.0.0.1:1", Cursor::new(b"PING\n"), Vec::new()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn reports_unix_socket_connection_failure() {
        let path = std::env::temp_dir().join(format!("rustq-missing-{}.sock", std::process::id()));
        assert!(run_unix_client(&path, Cursor::new(b"PING\n"), Vec::new()).is_err());
    }
}
