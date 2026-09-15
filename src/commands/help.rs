use super::{Command, CommandInfo};
use crate::protocol::{Request, Response};

pub(super) struct HelpCommand;
pub(super) static COMMAND: HelpCommand = HelpCommand;

impl Command for HelpCommand {
    fn info(&self) -> CommandInfo {
        CommandInfo {
            name: "HELP",
            help: "HELP - List available commands and their usage",
        }
    }

    fn execute(&self, _request: &Request<'_>) -> Response {
        let names = super::COMMANDS
            .iter()
            .map(|command| command.help())
            .collect::<Vec<_>>();
        Response::simple(names.join(" | "))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Command, COMMAND};
    use crate::protocol::Request;
    use rstest::rstest;

    #[test]
    fn exposes_help_metadata() {
        assert_eq!(COMMAND.name(), "HELP");
        assert_eq!(COMMAND.help(), "HELP - List available commands and their usage");
    }

    #[rstest]
    #[case("HELP")]
    #[case("help")]
    #[case("HeLp")]
    fn lists_each_registered_command_with_help_text(#[case] input: &str) {
        let response = COMMAND.execute(&Request::parse(input).unwrap());
        let text = response.to_string();
        let entries = text.split(" | ").collect::<Vec<_>>();

        assert!(!entries.is_empty());
        assert!(entries.iter().all(|entry| entry.contains(" - ")));
    }
}
