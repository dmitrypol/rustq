use rustyline::{Editor, error::ReadlineError, history::DefaultHistory};
use std::io;
use std::path::{Path, PathBuf};

const HISTORY_FILE: &str = ".rustq_history";

pub(super) fn history_path(current_dir: &Path) -> PathBuf {
    current_dir.join(HISTORY_FILE)
}

pub(super) fn load_history(editor: &mut Editor<(), DefaultHistory>, path: &Path) -> io::Result<()> {
    match editor.load_history(path) {
        Ok(()) => Ok(()),
        Err(ReadlineError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io::Error::other(format!("could not load history: {error}"))),
    }
}

pub(super) fn save_history(editor: &mut Editor<(), DefaultHistory>, path: &Path) -> io::Result<()> {
    editor
        .save_history(path)
        .map_err(|error| io::Error::other(format!("could not save history: {error}")))
}

#[cfg(test)]
mod tests {
    use super::{history_path, load_history, save_history};
    use rustyline::{
        Editor,
        history::{DefaultHistory, History},
    };

    #[test]
    fn history_round_trip_tolerates_missing_file() {
        let workspace = tempfile::tempdir().unwrap();
        let path = history_path(workspace.path());
        let mut editor = Editor::<(), DefaultHistory>::new().unwrap();
        load_history(&mut editor, &path).unwrap();
        editor.add_history_entry("PING").unwrap();
        save_history(&mut editor, &path).unwrap();

        let mut restored = Editor::<(), DefaultHistory>::new().unwrap();
        load_history(&mut restored, &path).unwrap();
        assert_eq!(restored.history().len(), 1);
    }
}
