use crate::commands::{Command, CommandInfo};
use crate::protocol::{Request, Response};

pub(crate) struct ShutdownCommand;
pub(crate) static COMMAND: ShutdownCommand = ShutdownCommand;

impl Command for ShutdownCommand {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: "SHUTDOWN",
            help: "SHUTDOWN - Stop the server",
        }
    }

    fn execute(&self, _request: &Request<'_>) -> Response {
        Response::shutdown("OK")
    }
}

#[cfg(test)]
mod tests {
    use super::{COMMAND, Command, ShutdownCommand};
    use crate::protocol::Request;

    #[test]
    fn returns_ok_and_requests_server_shutdown() {
        let response = ShutdownCommand.execute(&Request::parse("SHUTDOWN").unwrap());

        assert_eq!(response.to_string(), "OK");
        assert!(response.requests_shutdown());
    }

    #[test]
    fn describes_shutdown_in_command_metadata() {
        let info = COMMAND.info();

        assert_eq!(info.name, "SHUTDOWN");
        assert_eq!(info.help, "SHUTDOWN - Stop the server");
    }
}
