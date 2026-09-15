use crate::commands::{Command, CommandInfo};
use crate::protocol::{Request, Response};

pub(crate) struct PingCommand;
pub(crate) static COMMAND: PingCommand = PingCommand;

impl Command for PingCommand {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: "PING",
            help: "PING - Check whether the server is reachable",
        }
    }

    fn execute(&self, _request: &Request<'_>) -> Response {
        Response::simple("PONG")
    }
}

#[cfg(test)]
mod tests {
    use super::COMMAND;
    use crate::commands::Command;
    use crate::protocol::{Request, Response};
    use rstest::rstest;

    #[rstest]
    #[case("PING")]
    #[case("ping")]
    #[case("PiNg")]
    fn responds_to_ping_case_insensitively(#[case] input: &str) {
        assert_eq!(
            COMMAND.execute(&Request::parse(input).unwrap()),
            Response::simple("PONG")
        );
    }
}
