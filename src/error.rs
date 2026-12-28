//! The failure of the state folder, and what the reader of stderr must know.

use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The step that fits one failure of the state folder.
#[derive(Debug)]
pub enum Failure {
    UseFolder,
    CreateMarker,
    ReadMarker,
    RemoveMarker,
}

/// The state folder, or one marker in it, cannot be used. `path` is the folder
/// for `UseFolder`, and the marker for the other failures.
#[derive(Debug)]
pub struct StateError {
    pub failure: Failure,
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cause = &self.source;
        let path = self.path.display();
        let folder = self.path.parent().unwrap_or(&self.path).display();
        let marker =
            format!("Marker: {path}. Cause: {cause}. Or set XDG_STATE_HOME to a writable folder.");
        match self.failure {
            Failure::UseFolder => write!(
                f,
                "check skipped. Set XDG_STATE_HOME to a writable folder: cannot use {path}.\nCause: {cause}. Or run chmod u+rwx '{path}' if it exists."
            ),
            Failure::CreateMarker if cause.kind() == ErrorKind::InvalidFilename => write!(
                f,
                "check skipped: the session id is too long for a file name.\nCause: {cause}. Report it at https://github.com/tupe12334/rein-first/issues."
            ),
            Failure::CreateMarker => write!(
                f,
                "check skipped. Run chmod u+rwx '{folder}': cannot create a marker there.\n{marker}"
            ),
            Failure::ReadMarker => write!(
                f,
                "check skipped. Run chmod u+rwx '{folder}': cannot read a marker there.\n{marker}"
            ),
            Failure::RemoveMarker => write!(
                f,
                "check skipped. Make {folder} writable and empty it: an expired marker is stuck.\n{marker}"
            ),
        }
    }
}
