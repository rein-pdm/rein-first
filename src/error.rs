//! The errors of the check. Each message has the cause and the next step on
//! line 1. Line 1 of a state error names the state folder, except for a session
//! id that is too long. Only the state folder errors add line 2, with the path
//! and the full cause.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

/// The next step for a state folder that cannot be used. Used after `Set ` or `Or set `.
const HOME_STEP: &str = "XDG_STATE_HOME to a writable folder (absolute path).";

/// The error of [`check`](crate::check) and of the hook binary.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The hook input is not one hook event. Holds the text of the parser.
    Event(String),
    /// The first argument is not a known option. Holds the argument as given.
    UnknownArgument(OsString),
    /// The reply was not built, so nothing was written. Holds the text of polyhook.
    BuildReply(String),
    /// The output was not written.
    Reply(io::Error),
    /// There is no home directory for the state folder.
    NoHome,
    /// The state folder, or one file in it, cannot be used.
    State(StateError),
}

/// The step that fits one failure of the state folder.
#[derive(Debug)]
#[non_exhaustive]
pub enum Failure {
    UseFolder,
    CreateFile,
    ReadFile,
    RemoveFile,
}

/// The state folder, or one file in it, cannot be used. `path` is the folder
/// for `UseFolder`, and the file for the other failures.
#[derive(Debug)]
#[non_exhaustive]
pub struct StateError {
    pub failure: Failure,
    pub path: PathBuf,
    pub source: io::Error,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Event(text) => {
                write!(
                    f,
                    "check skipped, {text}. Send one hook event as JSON on stdin."
                )
            }
            Error::UnknownArgument(arg) => {
                write!(
                    f,
                    "unknown argument {:?}. Run rein-first --help.",
                    arg.to_string_lossy()
                )
            }
            Error::BuildReply(text) => write!(
                f,
                "the reply was not built, {text}. Report it at https://github.com/tupe12334/rein-first/issues."
            ),
            Error::Reply(cause) => write!(
                f,
                "the output was not sent, {cause}. Check the program that reads the output of rein-first."
            ),
            Error::NoHome => write!(f, "check skipped, no home directory. Set {HOME_STEP}"),
            Error::State(state) => write!(f, "{state}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Reply(cause) => Some(cause),
            Error::State(state) => Some(&state.source),
            _ => None,
        }
    }
}

impl std::error::Error for StateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Quotes `path` for the shell: each `'` becomes `'\''`.
fn shell_quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

impl From<StateError> for Error {
    fn from(state: StateError) -> Self {
        Error::State(state)
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cause = &self.source;
        let text = cause.to_string();
        let reason = text.split(" (os error ").next().unwrap_or(&text);
        let path = self.path.display().to_string();
        let folder = match self.failure {
            Failure::UseFolder => self.path.display(),
            _ => self.path.parent().unwrap_or(&self.path).display(),
        }
        .to_string();
        let quoted = shell_quote(&folder);
        // A chmod cannot fix EPERM (raw 1), a full disk or a read-only disk.
        let refused =
            cause.kind() == ErrorKind::PermissionDenied && cause.raw_os_error() != Some(1);
        if matches!(self.failure, Failure::CreateFile) && cause.kind() == ErrorKind::InvalidFilename
        {
            return write!(
                f,
                "check skipped, {reason}. Report it at https://github.com/tupe12334/rein-first/issues.\nThe session id or agent id is too long for the state file {path}. Cause: {cause}."
            );
        }
        let (head, step) = if refused && !matches!(self.failure, Failure::UseFolder) {
            (reason.to_string(), format!("Run chmod u+rwx {quoted}."))
        } else {
            (format!("{folder}: {reason}"), format!("Set {HOME_STEP}"))
        };
        let (what, target) = match self.failure {
            Failure::UseFolder => ("Cannot use", &folder),
            Failure::CreateFile => ("Cannot create the state file", &path),
            Failure::ReadFile => ("Cannot read the state file", &path),
            Failure::RemoveFile => ("Cannot delete the old state file", &path),
        };
        let tail = match (&self.failure, refused) {
            (Failure::UseFolder, true) => format!(" Or run chmod u+rwx {quoted} if it exists."),
            (_, true) => format!(" Or set {HOME_STEP}"),
            (_, false) => String::new(),
        };
        write!(
            f,
            "check skipped, {head}. {step}\n{what} {target}. Cause: {cause}.{tail}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_text(failure: Failure, code: i32) -> String {
        StateError {
            failure,
            path: PathBuf::from("/state/rein-first/s1-main"),
            source: io::Error::from_raw_os_error(code),
        }
        .to_string()
    }

    #[test]
    fn no_home_has_one_line_and_the_next_step() {
        let text = Error::NoHome.to_string();
        assert_eq!(
            text,
            "check skipped, no home directory. Set XDG_STATE_HOME to a writable folder (absolute path)."
        );
    }

    /// The reader of the output is not the cause, so the text must not send the user there.
    #[test]
    fn a_reply_that_is_not_built_asks_for_a_report() {
        let text = Error::BuildReply("bad value".into()).to_string();
        assert_eq!(
            text,
            "the reply was not built, bad value. Report it at https://github.com/tupe12334/rein-first/issues."
        );
    }

    /// A state folder that is a file (17, EEXIST) names the folder itself on line 1.
    #[test]
    fn a_state_folder_that_cannot_be_used_names_it_on_line_1() {
        let text = StateError {
            failure: Failure::UseFolder,
            path: PathBuf::from("/state/rein-first"),
            source: io::Error::from_raw_os_error(17),
        }
        .to_string();
        assert_eq!(
            text.lines().next().unwrap(),
            "check skipped, /state/rein-first: File exists. Set XDG_STATE_HOME to a writable folder (absolute path).",
            "{text}"
        );
    }

    /// A read-only (30) or full (28) disk cannot be fixed by chmod, so line 1 must not offer it.
    #[test]
    fn a_read_only_or_full_disk_gets_no_chmod_step() {
        let cases = [
            (Failure::CreateFile, 30),
            (Failure::ReadFile, 30),
            (Failure::RemoveFile, 30),
            (Failure::CreateFile, 28),
        ];
        for (failure, code) in cases {
            let text = state_text(failure, code);
            let line1 = text.lines().next().unwrap();
            assert!(
                line1.starts_with("check skipped, /state/rein-first: ")
                    && line1
                        .ends_with(". Set XDG_STATE_HOME to a writable folder (absolute path)."),
                "{code}: {text}"
            );
            assert!(!text.contains("chmod"), "{code}: {text}");
        }
    }

    /// A `'` in the folder must not end the quoted path in the chmod command.
    #[test]
    fn a_quote_in_the_folder_is_escaped_for_the_shell() {
        let text = StateError {
            failure: Failure::RemoveFile,
            path: PathBuf::from("/state/it's/rein-first/s1-main"),
            source: io::Error::from_raw_os_error(13),
        }
        .to_string();
        let line1 = text.lines().next().unwrap();
        assert!(
            line1.ends_with(r"Run chmod u+rwx '/state/it'\''s/rein-first'."),
            "{text}"
        );
    }

    /// Raw 1 (EPERM, a file flag) cannot be fixed by chmod. Raw 13 (EACCES) can.
    #[test]
    fn raw_1_gets_no_chmod_step_and_raw_13_does() {
        for failure in [Failure::CreateFile, Failure::ReadFile, Failure::RemoveFile] {
            let text = state_text(failure, 1);
            assert!(!text.contains("chmod"), "raw 1: {text}");
        }
        for failure in [Failure::CreateFile, Failure::ReadFile, Failure::RemoveFile] {
            let text = state_text(failure, 13);
            assert!(
                text.contains("chmod u+rwx '/state/rein-first'."),
                "raw 13: {text}"
            );
        }
    }
}
