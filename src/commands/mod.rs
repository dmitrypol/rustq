use crate::protocol::{Request, Response};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommandInfo {
    name: &'static str,
    help: &'static str,
}

pub(crate) trait Command: Sync {
    fn info(&self) -> CommandInfo;

    fn name(&self) -> &'static str {
        self.info().name
    }

    fn help(&self) -> &'static str {
        self.info().help
    }
    fn execute(&self, request: &Request<'_>) -> Response;
}

// The build script scans command modules and generates this registry, so adding
// a command file automatically includes it without editing a central list.
include!(concat!(env!("OUT_DIR"), "/command_registry.rs"));

pub(crate) fn dispatch(request: &Request<'_>) -> Response {
    COMMANDS
        .iter()
        .find(|command| command.name().eq_ignore_ascii_case(request.name))
        .map_or_else(
            || Response::error("unknown request"),
            |command| command.execute(request),
        )
}

#[cfg(test)]
mod tests {
    use super::{COMMANDS, dispatch};
    use crate::protocol::Request;
    use crate::protocol::Response;
    use rstest::rstest;

    #[rstest]
    #[case("ping", "PONG")]
    #[case("echo hello", "hello")]
    #[case("PING extra", "PONG")]
    fn dispatches_registered_commands_case_insensitively(
        #[case] request: &str,
        #[case] expected: &str,
    ) {
        assert_eq!(
            dispatch(&Request::parse(request).unwrap()),
            Response::simple(expected)
        );
    }

    #[test]
    fn reports_unknown_and_empty_commands() {
        assert_eq!(
            dispatch(&Request::parse("NOPE").unwrap()),
            Response::error("unknown request")
        );
        assert!(Request::parse("  \n").is_none());
    }

    #[test]
    fn generated_registry_contains_each_command_module() {
        let names = COMMANDS
            .iter()
            .map(|command| command.name())
            .collect::<Vec<_>>();

        assert_eq!(names, ["INFO", "PING", "SHUTDOWN", "ECHO", "HELP"]);
    }

    #[test]
    fn dispatches_shutdown_with_a_server_shutdown_directive() {
        let response = dispatch(&Request::parse("sHuTdOwN ignored").unwrap());

        assert_eq!(response.to_string(), "OK");
        assert!(response.requests_shutdown());
    }

    #[test]
    fn registered_commands_have_complete_metadata() {
        assert!(
            COMMANDS.iter().all(|command| {
                !command.info().name.is_empty() && !command.info().help.is_empty()
            })
        );
    }
}
