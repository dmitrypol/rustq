use super::{Command, CommandInfo};
use crate::protocol::{Request, Response};

pub(super) struct EchoCommand;
pub(super) static COMMAND: EchoCommand = EchoCommand;

impl Command for EchoCommand {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: "ECHO",
            help: "ECHO <text...> - Echo the provided text",
        }
    }

    fn execute(&self, request: &Request<'_>) -> Response {
        Response::simple(request.arguments.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Command, EchoCommand};
    use crate::protocol::{Request, Response};
    use rstest::rstest;

    #[rstest]
    #[case("ECHO hello rustq", "hello rustq")]
    #[case("echo one two three", "one two three")]
    #[case("ECHO", "")]
    fn echoes_all_arguments(#[case] input: &str, #[case] expected: &str) {
        let request = Request::parse(input).unwrap();
        assert_eq!(
            EchoCommand.execute(&request),
            Response::simple(expected)
        );
    }
}
