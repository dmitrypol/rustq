use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static START_TIME: OnceLock<Instant> = OnceLock::new();
static CONNECTED_CLIENTS: AtomicU64 = AtomicU64::new(0);
static TOTAL_COMMANDS: AtomicU64 = AtomicU64::new(0);

/// Process-wide server statistics exposed by the INFO command.
pub struct Stats;

impl Stats {
    pub fn initialize() {
        let _ = START_TIME.set(Instant::now());
    }
    pub fn uptime_in_seconds() -> u64 {
        START_TIME.get_or_init(Instant::now).elapsed().as_secs()
    }
    pub fn connected_clients() -> u64 {
        CONNECTED_CLIENTS.load(Ordering::Relaxed)
    }
    pub fn total_commands_processed() -> u64 {
        TOTAL_COMMANDS.load(Ordering::Relaxed)
    }
    pub fn record_command() {
        TOTAL_COMMANDS.fetch_add(1, Ordering::Relaxed);
    }
}

/// RAII guard that keeps the connected-client count accurate.
pub struct ClientGuard;

impl ClientGuard {
    pub fn new() -> Self {
        CONNECTED_CLIENTS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        CONNECTED_CLIENTS.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::Stats;

    #[test]
    fn tracks_connected_clients_with_guard_lifetime() {
        let before = Stats::connected_clients();
        let guard = super::ClientGuard::new();
        assert_eq!(Stats::connected_clients(), before + 1);
        drop(guard);
        assert_eq!(Stats::connected_clients(), before);
    }

    #[test]
    fn tracks_processed_commands() {
        let before = Stats::total_commands_processed();
        Stats::record_command();
        assert_eq!(Stats::total_commands_processed(), before + 1);
    }

    #[test]
    fn reports_uptime() {
        Stats::initialize();
        assert!(Stats::uptime_in_seconds() < 1_000_000);
    }
}
