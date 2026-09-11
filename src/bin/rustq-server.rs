use rustq::{Config, respond};
use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

const STARTUP_BANNER: &str = r"  ____            ___
 |  _ \ _   _ ___/ _ \ _   _  ___
 | |_) | | | / __| | | | | | |/ _ \
 |  _ <| |_| \__ \ |_| | |_| |  __/
 |_| \_\__,_|___/\__\_\__,_|\___|";

fn main() -> io::Result<()> {
    let config_path = env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".to_owned());
    run_server(&config_path)
}

fn run_server(config_path: &str) -> io::Result<()> {
    let config = Config::load(&config_path)?;
    let listener = TcpListener::bind(config.address()?)?;
    println!("{STARTUP_BANNER}");
    eprintln!("rustq-server listening on {}", listener.local_addr()?);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                thread::spawn(|| {
                    if let Err(error) = handle_client(stream) {
                        eprintln!("client connection failed: {error}");
                    }
                });
            }
            Err(error) => eprintln!("failed to accept client: {error}"),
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
