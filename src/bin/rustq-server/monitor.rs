use super::connection::ShutdownToken;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;
use tracing::{error, warn};

const MAX_HTTP_REQUEST_LENGTH: usize = 8 * 1024;
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(10);

pub(super) fn serve_monitor(listener: TcpListener, shutdown: ShutdownToken) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let mut streams = listener.incoming();
    while !shutdown.is_requested() {
        match streams.next() {
            Some(Ok(stream)) => {
                if let Err(error) = stream.set_nonblocking(false) {
                    warn!(%error, "failed to configure monitor connection");
                    continue;
                }
                thread::spawn(move || {
                    if let Err(error) = handle_monitor_connection(stream) {
                        error!(%error, "monitor connection failed");
                    }
                });
            }
            Some(Err(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_RETRY_DELAY);
            }
            Some(Err(error)) => warn!(%error, "failed to accept monitor connection"),
            None => break,
        }
    }
    Ok(())
}

fn handle_monitor_connection(mut stream: TcpStream) -> io::Result<()> {
    let mut request = String::new();
    let bytes_read = BufReader::new(stream.try_clone()?)
        .take((MAX_HTTP_REQUEST_LENGTH + 1) as u64)
        .read_line(&mut request)?;
    let (status, body) = if bytes_read == 0 || bytes_read > MAX_HTTP_REQUEST_LENGTH {
        ("400 Bad Request", "bad request".to_owned())
    } else {
        match request.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["GET", "/info", _] => ("200 OK", info_body()),
            [method, _, _] if *method != "GET" => ("405 Method Not Allowed", String::new()),
            _ => ("404 Not Found", String::new()),
        }
    };
    let content_type = if status == "200 OK" {
        "application/json"
    } else {
        "text/plain; charset=utf-8"
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn info_body() -> String {
    format!(
        "{{\"uptime_in_seconds\":{},\"connected_clients\":{},\"total_commands_processed\":{}}}",
        rustq::stats::Stats::uptime_in_seconds(),
        rustq::stats::Stats::connected_clients(),
        rustq::stats::Stats::total_commands_processed(),
    )
}

#[cfg(test)]
mod tests {
    use super::handle_monitor_connection;
    use std::io::{BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn request(raw: &[u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_monitor_connection(stream).unwrap();
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(raw).unwrap();
        let mut response = String::new();
        BufReader::new(client)
            .read_to_string(&mut response)
            .unwrap();
        server.join().unwrap();
        response
    }

    #[test]
    fn serves_info_as_json() {
        let response = request(b"GET /info HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.contains("Content-Type: application/json\r\n"));
        assert!(response.contains("\"uptime_in_seconds\":"));
        assert!(response.contains("\"connected_clients\":"));
        assert!(response.contains("\"total_commands_processed\":"));
    }

    #[test]
    fn rejects_non_get_and_unknown_paths() {
        assert!(request(b"POST /info HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 405"));
        assert!(request(b"GET /other HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
    }
}
