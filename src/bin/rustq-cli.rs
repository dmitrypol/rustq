use clap::Parser;
use rustq::{DEFAULT_PORT, args::ConnectionArgs};
use rustyline::{Editor, error::ReadlineError, history::DefaultHistory};
use std::io::{self, BufRead, IsTerminal, Write};

#[path = "rustq-cli/client.rs"]
mod client;
#[path = "rustq-cli/history.rs"]
mod history;

use client::{Client, ClientConnection, Endpoint};
use history::{history_path, load_history, save_history};

#[derive(Debug, Parser)]
#[command(name = "rustq-cli")]
struct Args {
    #[arg(short = 'H', long, default_value = "127.0.0.1")]
    host: String,

    #[command(flatten)]
    connection: ConnectionArgs,

    #[arg(value_name = "COMMAND", num_args = 1..)]
    commands: Vec<String>,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let endpoint = match args.connection.unixsocket {
        #[cfg(unix)]
        Some(path) => Endpoint::Unix(path),
        #[cfg(not(unix))]
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unix sockets are not supported on this platform",
            ));
        }
        None => Endpoint::Tcp(format!(
            "{}:{}",
            args.host,
            args.connection.port.unwrap_or(DEFAULT_PORT)
        )),
    };
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !args.commands.is_empty() {
        let output = stdout.lock();
        return run_commands(&endpoint, &args.commands, output);
    }
    if stdin.is_terminal() {
        return run_interactive(&endpoint);
    }
    let input = stdin.lock();
    let output = stdout.lock();
    run_client(&endpoint, input, output)
}

fn run_commands<W: Write>(endpoint: &Endpoint, commands: &[String], output: W) -> io::Result<()> {
    run_commands_stream(endpoint.connect()?, commands, output)
}

fn run_commands_stream<S: ClientConnection, W: Write>(
    stream: S,
    commands: &[String],
    mut output: W,
) -> io::Result<()> {
    let mut client = Client::connect(stream)?;
    for command in commands {
        match client.execute(command) {
            Ok(response) => write_response(&mut output, command, &response)?,
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                writeln!(output, "Error: {error}")?
            }
            Err(error) => return Err(error),
        }
    }
    output.flush()
}

fn run_interactive(endpoint: &Endpoint) -> io::Result<()> {
    let stdout = io::stdout();
    run_interactive_stream(endpoint.connect()?, &endpoint.display_name(), stdout.lock())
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
                    Ok(response) => write_response(&mut output, &command, &response)?,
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

fn run_client<R: BufRead, W: Write>(endpoint: &Endpoint, input: R, output: W) -> io::Result<()> {
    run_client_stream(endpoint.connect()?, input, output, &endpoint.display_name())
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
        write_response(&mut output, &command, &response)?;
        write!(output, "{prompt}> ")?;
        output.flush()?;
        command.clear();
    }
    Ok(())
}

fn write_response<W: Write>(output: &mut W, command: &str, response: &str) -> io::Result<()> {
    if matches!(
        command.trim().to_ascii_uppercase().as_str(),
        "HELP" | "INFO"
    ) {
        if !response.trim().is_empty() {
            for line in response.split(" | ") {
                writeln!(output, "{}", line.trim())?;
            }
        }
    } else {
        output.write_all(response.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Args, Endpoint, run_client, run_commands, write_response};
    use clap::Parser;
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread;

    fn formatted_response(command: &str, response: &str) -> Vec<u8> {
        let mut output = Vec::new();
        write_response(&mut output, command, response).unwrap();
        output
    }

    #[test]
    fn uses_the_shared_default_address() {
        let defaults = Args::try_parse_from(["rustq-cli"]).unwrap();
        assert_eq!(defaults.host, "127.0.0.1");
        assert_eq!(defaults.connection.port, None);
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
                .connection
                .port,
            Some(4321)
        );
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--unixsocket", "/tmp/rustq.sock"])
                .unwrap()
                .connection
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

    #[test]
    fn formats_help_with_one_command_per_line() {
        assert_eq!(
            formatted_response(
                "help",
                "INFO - Show server, client, and command statistics | PING - Check whether the server is reachable | ECHO <text...> - Echo the provided text | HELP - List available commands and their usage",
            ),
            b"INFO - Show server, client, and command statistics\nPING - Check whether the server is reachable\nECHO <text...> - Echo the provided text\nHELP - List available commands and their usage\n"
        );
    }

    #[test]
    fn formats_info_with_one_field_per_line() {
        assert_eq!(
            formatted_response(
                "info",
                "# Server | rustq_version:0.1.0 | uptime_in_seconds:0"
            ),
            b"# Server\nrustq_version:0.1.0\nuptime_in_seconds:0\n"
        );
    }

    #[test]
    fn preserves_non_help_responses() {
        assert_eq!(formatted_response("PING", "PONG\n"), b"PONG\n");
    }

    #[test]
    fn formats_help_case_insensitively_and_normalizes_whitespace() {
        assert_eq!(
            formatted_response("  HeLp  ", " PING - Check server | ECHO - Echo text "),
            b"PING - Check server\nECHO - Echo text\n"
        );
    }

    #[test]
    fn formats_empty_help_without_output() {
        assert!(formatted_response("HELP", "").is_empty());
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
            &Endpoint::Tcp(address.to_string()),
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
        run_commands(&Endpoint::Tcp(address.to_string()), &commands, &mut output).unwrap();
        assert_eq!(output, b"PONG\nPONG\n");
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
        run_commands(&Endpoint::Tcp(address.to_string()), &commands, &mut output).unwrap();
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
        let error =
            run_commands(&Endpoint::Tcp(address.to_string()), &commands, Vec::new()).unwrap_err();
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
        ));
        server.join().unwrap();
    }

    #[test]
    fn reports_connection_failure() {
        assert!(
            run_client(
                &Endpoint::Tcp("127.0.0.1:1".to_owned()),
                Cursor::new(b"PING\n"),
                Vec::new()
            )
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn reports_unix_socket_connection_failure() {
        let path = std::env::temp_dir().join(format!("rustq-missing-{}.sock", std::process::id()));
        assert!(run_client(&Endpoint::Unix(path), Cursor::new(b"PING\n"), Vec::new()).is_err());
    }
}
