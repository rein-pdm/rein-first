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
        let kind = cause.kind();
        let path = self.path.display();
        let folder = match self.failure {
            Failure::UseFolder => self.path.display(),
            _ => self.path.parent().unwrap_or(&self.path).display(),
        };
        let marker =
            format!("Marker: {path}. Cause: {cause}. Or set XDG_STATE_HOME to a writable folder.");
        match (&self.failure, kind) {
            (Failure::CreateMarker, ErrorKind::InvalidFilename) => write!(
                f,
                "check skipped: the session id or agent id is too long for a file name.\nCause: {cause}. Report it at https://github.com/tupe12334/rein-first/issues."
            ),
            (Failure::CreateMarker, ErrorKind::PermissionDenied) => write!(
                f,
                "check skipped. Run chmod u+rwx '{folder}': cannot create a marker there.\n{marker}"
            ),
            (Failure::ReadMarker, ErrorKind::PermissionDenied) => write!(
                f,
                "check skipped. Run chmod u+rwx '{folder}': cannot read a marker there.\n{marker}"
            ),
            (Failure::RemoveMarker, other) if other != ErrorKind::ReadOnlyFilesystem => write!(
                f,
                "check skipped. Make {folder} writable and empty it: an expired marker is stuck.\n{marker}"
            ),
            (Failure::UseFolder, ErrorKind::PermissionDenied) => write!(
                f,
                "check skipped. Set XDG_STATE_HOME to a writable folder: cannot use {folder}.\nCause: {cause}. Or run chmod u+rwx '{folder}' if it exists."
            ),
            (Failure::UseFolder, _) => write!(
                f,
                "check skipped. Set XDG_STATE_HOME to a writable folder: cannot use {folder}.\nCause: {cause}."
            ),
            (Failure::CreateMarker | Failure::ReadMarker | Failure::RemoveMarker, _) => write!(
                f,
                "check skipped. Set XDG_STATE_HOME to a writable folder: cannot use {folder}.\nMarker: {path}. Cause: {cause}."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A read-only or full disk cannot be fixed by chmod, so line 1 must not offer it.
    #[test]
    fn a_read_only_or_full_disk_gets_no_chmod_step() {
        let marker = PathBuf::from("/state/rein/marker");
        let cases = [
            (Failure::CreateMarker, ErrorKind::ReadOnlyFilesystem),
            (Failure::ReadMarker, ErrorKind::ReadOnlyFilesystem),
            (Failure::RemoveMarker, ErrorKind::ReadOnlyFilesystem),
            (Failure::CreateMarker, ErrorKind::StorageFull),
        ];
        for (failure, kind) in cases {
            let error = StateError {
                failure,
                path: marker.clone(),
                source: kind.into(),
            };
            let text = error.to_string();
            let line1 = text.lines().next().unwrap();
            assert_eq!(
                line1,
                "check skipped. Set XDG_STATE_HOME to a writable folder: cannot use /state/rein.",
                "{kind:?}"
            );
            assert!(!text.contains("chmod"), "{kind:?}: {text}");
            assert!(
                text.contains("Marker: /state/rein/marker."),
                "{kind:?}: {text}"
            );
        }
    }
}
