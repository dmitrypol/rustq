use crate::commands::{Command, CommandInfo};
use crate::protocol::{Request, Response};

pub(crate) struct InfoCommand;
pub(crate) static COMMAND: InfoCommand = InfoCommand;

impl Command for InfoCommand {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: "INFO",
            help: "INFO - Show server, client, and command statistics",
        }
    }

    fn execute(&self, _request: &Request<'_>) -> Response {
        Response::simple(format!(
            "# Server | rustq_version:{} | uptime_in_seconds:{} | # Clients | connected_clients:{} | # Stats | total_commands_processed:{}",
            env!("CARGO_PKG_VERSION"),
            crate::stats::Stats::uptime_in_seconds(),
            crate::stats::Stats::connected_clients(),
            crate::stats::Stats::total_commands_processed(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::commands::Command;
    use crate::protocol::Request;

    #[test]
    fn reports_server_client_and_command_stats() {
        let response = super::COMMAND.execute(&Request::parse("INFO").unwrap());
        let text = response.to_string();
        assert!(text.contains("# Server"));
        assert!(text.contains("rustq_version:"));
        assert!(text.contains("uptime_in_seconds:"));
        assert!(text.contains("# Clients"));
        assert!(text.contains("connected_clients:"));
        assert!(text.contains("# Stats"));
        assert!(text.contains("total_commands_processed:"));
    }
}
