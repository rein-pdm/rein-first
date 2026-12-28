//! The failure of the state folder, and what the reader of stderr must know.

use std::fmt;
use std::path::PathBuf;

/// The state folder, or one marker in it, cannot be used.
#[derive(Debug)]
pub struct StateError {
    pub action: &'static str,
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "check did not run. Delete {}, make its folder writable, or set XDG_STATE_HOME to a writable folder. Cause: cannot {}: {}",
            self.path.display(),
            self.action,
            self.source
        )
    }
}
