//! Remembers which agents already got the message, as one empty file each.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use crate::error::{Failure, StateError};

/// After this time the next call is a first call again.
const RESET_AFTER: Duration = Duration::from_secs(30 * 60);

/// Returns true for the first call of `key` since the last reset.
pub fn is_first_call(dir: &Path, key: &str) -> Result<bool, StateError> {
    fs::create_dir_all(dir).map_err(|e| state_error(Failure::UseFolder, dir, e))?;
    remove_expired(dir)?;
    // `create_new` is atomic, so only one of two calls at once is the first.
    let marker = dir.join(file_name(key));
    match fs::File::create_new(&marker) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(state_error(Failure::CreateFile, &marker, e)),
    }
}

/// Removes expired markers. A marker that cannot be removed is an error, so the
/// caller fails instead of passing. `NotFound` is skipped: another call can
/// remove the same file first.
fn remove_expired(dir: &Path) -> Result<(), StateError> {
    let entries = fs::read_dir(dir).map_err(|e| state_error(Failure::UseFolder, dir, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| state_error(Failure::UseFolder, dir, e))?;
        let path = entry.path();
        let modified = match fs::symlink_metadata(&path).and_then(|meta| meta.modified()) {
            Ok(time) => time,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(state_error(Failure::ReadFile, &path, e)),
        };
        // A time far in the future is stale too: the clock moved back. A small skew is not.
        let distance = modified.elapsed().unwrap_or_else(|ahead| ahead.duration());
        if distance >= RESET_AFTER {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(state_error(Failure::RemoveFile, &path, e)),
            }
        }
    }
    Ok(())
}

/// Builds the error that tells the reader what failed and where.
fn state_error(failure: Failure, path: &Path, source: std::io::Error) -> StateError {
    StateError {
        failure,
        path: path.to_path_buf(),
        source,
    }
}

/// The key comes from the hook input, so it must not leave the state folder.
fn file_name(key: &str) -> String {
    key.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}
