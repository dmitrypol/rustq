use crate::protocol::{Request, Response};

pub(crate) trait Command: Sync {
    fn name(&self) -> &'static str;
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

    #[test]
    fn dispatches_registered_command_case_insensitively() {
        assert_eq!(
            dispatch(&Request::parse("ping").unwrap()),
            Response::simple("PONG")
        );
        assert_eq!(
            dispatch(&Request::parse("echo hello").unwrap()),
            Response::simple("hello")
        );
        assert_eq!(
            dispatch(&Request::parse("PING extra").unwrap()),
            Response::simple("PONG")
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

        assert_eq!(names, ["PING", "ECHO"]);
    }
}
