use super::Command;
use crate::protocol::{Request, Response};

pub(super) struct EchoCommand;
pub(super) static COMMAND: EchoCommand = EchoCommand;

impl Command for EchoCommand {
    fn name(&self) -> &'static str {
        "ECHO"
    }

    fn execute(&self, request: &Request<'_>) -> Response {
        Response::simple(request.arguments.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Command, EchoCommand};
    use crate::protocol::{Request, Response};

    #[test]
    fn echoes_all_arguments() {
        let request = Request::parse("ECHO hello rustq").unwrap();
        assert_eq!(
            EchoCommand.execute(&request),
            Response::simple("hello rustq")
        );
    }
}
