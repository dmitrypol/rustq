use std::fmt::{self, Display, Formatter};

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
        let command = line.trim();
        if command.is_empty() {
            None
        } else if command.eq_ignore_ascii_case("PING") {
            Some(Self::Ping)
        } else {
            Some(Self::Unknown)
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::{PING_COMMAND, PONG_RESPONSE, Response, respond};
    use rstest::rstest;

    #[rstest]
    #[case(PING_COMMAND, Some(Response::Pong))]
    #[case("ping\n", Some(Response::Pong))]
    #[case("\n", None)]
    #[case("NOPE", Some(Response::UnknownRequest))]
    fn responds_to_each_request(#[case] request: &str, #[case] expected: Option<Response>) {
        assert_eq!(respond(request), expected);
    }

    #[test]
    fn formats_each_response() {
        assert_eq!(Response::Pong.to_string(), PONG_RESPONSE);
        assert_eq!(Response::UnknownRequest.to_string(), "ERR unknown request");
    }
}
