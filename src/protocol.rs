use crate::commands;
use std::fmt::{self, Display, Formatter};

pub const PONG_RESPONSE: &str = "PONG";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Request<'a> {
    pub(crate) name: &'a str,
    pub(crate) arguments: Vec<&'a str>,
}

impl<'a> Request<'a> {
    pub(crate) fn parse(line: &'a str) -> Option<Self> {
        let mut tokens = line.split_whitespace();
        Some(Self {
            name: tokens.next()?,
            arguments: tokens.collect(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response(String);

impl Response {
    pub(crate) fn simple(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub(crate) fn error(message: impl Into<String>) -> Self {
        Self::simple(format!("ERR {}", message.into()))
    }
}

impl Display for Response {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub fn respond(line: &str) -> Option<Response> {
    Request::parse(line).map(|request| commands::dispatch(&request))
}

#[cfg(test)]
mod tests {
    use super::{PONG_RESPONSE, Request, Response};

    #[test]
    fn formats_each_response() {
        assert_eq!(Response::simple(PONG_RESPONSE).to_string(), PONG_RESPONSE);
        assert_eq!(Response::simple("hello").to_string(), "hello");
        assert_eq!(
            Response::error("unknown request").to_string(),
            "ERR unknown request"
        );
    }

    #[test]
    fn parses_request_tokens() {
        assert_eq!(
            Request::parse("SET key value"),
            Some(Request {
                name: "SET",
                arguments: vec!["key", "value"]
            })
        );
        assert!(Request::parse("  \n").is_none());
    }
}
