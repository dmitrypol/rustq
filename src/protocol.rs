pub const PING_COMMAND: &str = "PING\n";
pub const PONG_RESPONSE: &str = "PONG";
const UNKNOWN_RESPONSE: &str = "ERR unknown request";

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Ping,
    Unknown,
}

impl Request {
    fn parse(line: &str) -> Option<Self> {
        match line.trim() {
            "PING" => Some(Self::Ping),
            "" => None,
            _ => Some(Self::Unknown),
        }
    }
}

use std::fmt::{self, Display, Formatter};

#[derive(Debug, PartialEq, Eq)]
pub enum Response {
    Pong,
    UnknownRequest,
}

impl Response {
    fn pong() -> Self {
        Self::Pong
    }

    fn unknown_request() -> Self {
        Self::UnknownRequest
    }
}

impl Display for Response {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pong => formatter.write_str(PONG_RESPONSE),
            Self::UnknownRequest => formatter.write_str(UNKNOWN_RESPONSE),
        }
    }
}

pub fn respond(line: &str) -> Option<Response> {
    Request::parse(line).map(|request| match request {
        Request::Ping => Response::pong(),
        Request::Unknown => Response::unknown_request(),
    })
}
