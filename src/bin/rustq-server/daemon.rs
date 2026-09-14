#[cfg(unix)]
use daemonize2::Daemonize;
use rustq::Config;
use std::io;
use std::path::PathBuf;

pub(super) struct PidFileGuard {
    pub(super) path: PathBuf,
}

impl Drop for PidFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(super) fn daemonize(config: &Config) -> io::Result<Option<PidFileGuard>> {
    if !config.daemon().enabled() {
        return Ok(None);
    }
    #[cfg(not(unix))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "daemon mode is only supported on Unix platforms",
    ));
    #[cfg(unix)]
    {
        let pid_path = config.daemon().pid_file().clone();
        let working_directory = std::env::current_dir()?;
        unsafe {
            Daemonize::new()
                .pid_file(&pid_path)
                .working_directory(working_directory)
                .start()
        }
        .map_err(|error| io::Error::other(error.to_string()))?;
        Ok(Some(PidFileGuard { path: pid_path }))
    }
}

#[cfg(test)]
mod tests {
    use super::{PidFileGuard, daemonize};
    use rustq::Config;
    use tempfile::tempdir;

    #[test]
    fn does_not_daemonize_when_disabled() {
        assert!(daemonize(&Config::default()).unwrap().is_none());
    }

    #[test]
    fn removes_pid_file_when_guard_is_dropped() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("rustq-server.pid");
        std::fs::write(&path, "1234\n").unwrap();
        {
            let _guard = PidFileGuard { path: path.clone() };
            assert!(path.exists());
        }
        assert!(!path.exists());
    }
}
