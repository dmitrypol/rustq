use super::super::Command;
use crate::protocol::{Request, Response};

pub(crate) struct PingCommand;
pub(crate) static COMMAND: PingCommand = PingCommand;

impl Command for PingCommand {
    fn name(&self) -> &'static str {
        "PING"
    }

    fn execute(&self, _request: &Request<'_>) -> Response {
        Response::simple("PONG")
    }
}

#[cfg(test)]
mod tests {
    use super::{super::super::Command, COMMAND};
    use crate::protocol::{Request, Response};

    #[test]
    fn responds_to_ping_case_insensitively() {
        for input in ["PING", "ping", "PiNg"] {
            assert_eq!(
                COMMAND.execute(&Request::parse(input).unwrap()),
                Response::simple("PONG")
            );
        }
    }
}
