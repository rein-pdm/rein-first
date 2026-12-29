use std::fs;
use std::io;
#[cfg(unix)]
use std::io::Write;
use std::path::Path;
use std::process::Output;
#[cfg(unix)]
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use assert_cmd::Command;
use tempfile::TempDir;

/// Builds a PreToolUse event. Inputs here never contain quotes, so `format!` is safe.
fn event(tool: &str, session: &str, agent: Option<&str>) -> String {
    let agent = agent
        .map(|a| format!(r#","agent_id":"{a}""#))
        .unwrap_or_default();
    format!(
        r#"{{"hook_event_name":"PreToolUse","tool_name":"{tool}","tool_input":{{}},"session_id":"{session}"{agent}}}"#
    )
}

/// Runs the hook once and returns its stdout.
fn run(state: &Path, input: &str) -> String {
    let out = Command::cargo_bin("rein-first")
        .unwrap()
        .env("XDG_STATE_HOME", state)
        .env("POLYHOOK_CALLER", "claude-code")
        .write_stdin(input.to_string())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(out).unwrap()
}

/// True when the hook blocked the call. A pass must be exactly `{}`, never "allow".
fn is_blocked(stdout: &str) -> bool {
    if stdout.contains(r#""permissionDecision":"deny""#) {
        assert!(
            stdout.contains("rein programs"),
            "block message missing: {stdout}"
        );
        return true;
    }
    assert_eq!(stdout.trim(), "{}", "pass must be neutral: {stdout}");
    false
}

fn marker_dir(state: &Path) -> std::path::PathBuf {
    state.join("rein-first")
}

fn markers(state: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(marker_dir(state))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

/// Runs the hook for a call that must fail. Returns the output, so the caller can
/// restore a folder mode before it asserts.
fn failing_run(state: &Path, input: &str) -> Output {
    Command::cargo_bin("rein-first")
        .unwrap()
        .env("XDG_STATE_HOME", state)
        .env("POLYHOOK_CALLER", "claude-code")
        .write_stdin(input.to_string())
        .output()
        .unwrap()
}

/// Runs the hook with a stdout whose write side is shut down before the start, so each
/// reply write fails at any time. The stdout is a socket, not a pipe: on macOS a child of
/// another test thread can keep a pipe's read end open, and then the write would succeed.
#[cfg(unix)]
fn run_with_closed_stdout(state: &Path, args: &[&str], input: &str) -> Output {
    use std::net::Shutdown;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    let (_reader, writer) = UnixStream::pair().unwrap();
    writer.shutdown(Shutdown::Write).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_rein-first"))
        .args(args)
        .env("XDG_STATE_HOME", state)
        .env("POLYHOOK_CALLER", "claude-code")
        .stdin(Stdio::piped())
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// The system text of an error, without its ` (os error N)` end.
fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error ")
        .next()
        .unwrap_or(&text)
        .to_string()
}

/// The second stderr line of a run.
fn second_line(out: &Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    stderr.lines().nth(1).unwrap_or("").to_string()
}

/// A failed run exits 1, prints nothing to stdout, and has `line` as its first
/// stderr line. The binary puts `rein-first: ` before the message, and it is required.
fn assert_skipped(out: &Output, line: &str) {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr.lines().next().unwrap_or("");
    assert_eq!(first.strip_prefix("rein-first: "), Some(line), "{stderr}");
}

/// An output that could not be written: exit 1, and line 1 has the output text at both ends.
#[cfg(unix)]
fn assert_output_not_sent(out: &Output) {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr.lines().next().unwrap_or("");
    assert!(
        first.starts_with("rein-first: the output was not sent, "),
        "{stderr}"
    );
    assert!(!stderr.contains("write error"), "{stderr}");
    assert!(
        first.ends_with(". Check the program that reads the output of rein-first."),
        "{stderr}"
    );
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn blocks_the_first_call_then_passes() {
    for tool in ["WrapUp", "AskUserQuestion"] {
        let state = TempDir::new().unwrap();
        let input = event(tool, "s1", None);
        assert!(is_blocked(&run(state.path(), &input)), "{tool} first call");
        assert!(
            !is_blocked(&run(state.path(), &input)),
            "{tool} second call"
        );
        assert!(!is_blocked(&run(state.path(), &input)), "{tool} third call");
    }
}

#[test]
fn blocks_again_after_the_reset() {
    let state = TempDir::new().unwrap();
    let input = event("WrapUp", "s1", None);
    assert!(is_blocked(&run(state.path(), &input)));

    let set_age = |minutes: u64| {
        let when = SystemTime::now() - Duration::from_secs(minutes * 60);
        for path in markers(state.path()) {
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
    };

    set_age(29);
    assert!(
        !is_blocked(&run(state.path(), &input)),
        "29 minutes is still blocked"
    );

    set_age(31);
    assert!(
        is_blocked(&run(state.path(), &input)),
        "31 minutes must reset"
    );
    assert!(!is_blocked(&run(state.path(), &input)));
}

#[test]
fn a_time_far_in_the_future_resets_too() {
    let state = TempDir::new().unwrap();
    let input = event("WrapUp", "s1", None);
    assert!(is_blocked(&run(state.path(), &input)));

    let set_ahead = |minutes: u64| {
        let when = SystemTime::now() + Duration::from_secs(minutes * 60);
        for path in markers(state.path()) {
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
    };

    set_ahead(1);
    assert!(
        !is_blocked(&run(state.path(), &input)),
        "1 minute ahead is a small skew, the call must pass"
    );

    set_ahead(29);
    assert!(
        !is_blocked(&run(state.path(), &input)),
        "29 minutes ahead is a small skew, the call must pass"
    );

    set_ahead(31);
    assert!(
        is_blocked(&run(state.path(), &input)),
        "31 minutes ahead must reset"
    );
}

#[test]
fn each_session_and_subagent_has_its_own_blocker() {
    let state = TempDir::new().unwrap();
    assert!(is_blocked(&run(
        state.path(),
        &event("WrapUp", "s1", Some("a1"))
    )));
    assert!(is_blocked(&run(state.path(), &event("WrapUp", "s1", None))));
    assert!(is_blocked(&run(
        state.path(),
        &event("WrapUp", "../../s2", None)
    )));

    // Only the rein-first folder exists, and it holds one file per blocker.
    let entries: Vec<_> = fs::read_dir(state.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0], "rein-first");
    assert_eq!(markers(state.path()).len(), 3);
}

#[test]
fn ignores_other_tools() {
    let state = TempDir::new().unwrap();
    assert!(!is_blocked(&run(state.path(), &event("Bash", "s1", None))));
    assert!(is_blocked(&run(state.path(), &event("WrapUp", "s1", None))));
}

fn stop(reply: &str) -> String {
    format!(
        r#"{{"hook_event_name":"Stop","session_id":"s1","stop_hook_active":true,"last_assistant_message":"{reply}"}}"#
    )
}

#[test]
fn blocks_one_stop_that_asks_in_plain_text() {
    let state = TempDir::new().unwrap();
    // The words of the stop that no hook caught.
    let input = stop(
        "**Decision for you:** may I commit, push and open the pull request for landing#178? The merge deploys.",
    );
    let out = run(state.path(), &input);
    assert!(out.contains(r#""decision":"block""#), "{out}");
    assert!(out.contains("rein list"), "{out}");
    assert!(out.contains("do not do it another way"), "{out}");
    assert_eq!(run(state.path(), &input).trim(), "{}");
}

#[test]
fn blocks_a_stop_that_asks_after_a_comma_or_with_do_you_want() {
    for reply in [
        "If it is fine, may I push?",
        "Do you want me to merge?",
        "Shall I?",
        "May I?",
    ] {
        let state = TempDir::new().unwrap();
        let out = run(state.path(), &stop(reply));
        assert!(out.contains(r#""decision":"block""#), "{reply}: {out}");
    }
}

#[test]
fn passes_a_stop_without_a_question_for_the_user() {
    let state = TempDir::new().unwrap();
    for reply in [
        "I pushed the branch.",
        "Why does the build fail? The lock file is old.",
        "I may impact the cache. Is that all?",
        "Why can I not reach the server?",
    ] {
        assert_eq!(run(state.path(), &stop(reply)).trim(), "{}", "{reply}");
    }
}

#[test]
fn fails_open() {
    let state = TempDir::new().unwrap();
    let out = Command::cargo_bin("rein-first")
        .unwrap()
        .env("XDG_STATE_HOME", state.path())
        .write_stdin("no json")
        .output()
        .unwrap();
    assert_skipped(
        &out,
        "check skipped, JSON parse error: expected ident at line 1 column 2. Send one hook event as JSON on stdin.",
    );

    // A state path that is a file cannot hold the state folder: the hook must exit 1 and pass.
    let file = state.path().join("not-a-dir");
    fs::write(&file, "").unwrap();
    let out = failing_run(&file, &event("WrapUp", "s1", None));
    let cause = fs::create_dir_all(file.join("rein-first")).unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}: {}. Set XDG_STATE_HOME to a writable folder (absolute path).",
            marker_dir(&file).display(),
            reason(&cause)
        ),
    );
}

#[cfg(unix)]
#[test]
fn a_block_reply_to_a_closed_stdout_exits_1_with_the_output_text() {
    let state = TempDir::new().unwrap();
    let out = run_with_closed_stdout(state.path(), &[], &event("WrapUp", "s1", None));
    assert_output_not_sent(&out);
}

#[cfg(unix)]
#[test]
fn a_neutral_reply_to_a_closed_stdout_exits_1_with_the_output_text() {
    let state = TempDir::new().unwrap();
    let out = run_with_closed_stdout(state.path(), &[], &event("Bash", "s1", None));
    assert_output_not_sent(&out);
}

#[cfg(unix)]
#[test]
fn version_and_help_to_a_closed_stdout_exit_1_with_the_output_text() {
    let state = TempDir::new().unwrap();
    for arg in ["--version", "--help"] {
        // No stdin is sent: these arguments never read the hook event.
        let out = run_with_closed_stdout(state.path(), &[arg], "");
        assert_output_not_sent(&out);
    }
}

#[test]
fn an_unknown_argument_exits_1_and_names_it() {
    let state = TempDir::new().unwrap();
    let out = Command::cargo_bin("rein-first")
        .unwrap()
        .arg("--bogus")
        .env("XDG_STATE_HOME", state.path())
        .output()
        .unwrap();
    assert_skipped(
        &out,
        r#"unknown argument "--bogus". Run rein-first --help."#,
    );
}

#[cfg(unix)]
#[test]
fn an_argument_that_is_not_unicode_exits_1_without_a_panic() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let state = TempDir::new().unwrap();
    let out = Command::cargo_bin("rein-first")
        .unwrap()
        .arg(OsStr::from_bytes(b"\xff"))
        .env("XDG_STATE_HOME", state.path())
        .output()
        .unwrap();
    assert_skipped(
        &out,
        "unknown argument \"\u{FFFD}\". Run rein-first --help.",
    );
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("panicked"),
        "{out:?}"
    );
}

#[test]
fn fails_when_an_expired_marker_cannot_be_removed() {
    let state = TempDir::new().unwrap();
    // `remove_file` cannot remove a folder, so this expired marker stays.
    let stuck = marker_dir(state.path()).join("stuck");
    fs::create_dir_all(&stuck).unwrap();
    let when = SystemTime::now() - Duration::from_secs(31 * 60);
    fs::File::open(&stuck).unwrap().set_modified(when).unwrap();

    // A pass here would hide that the check does not run: the hook must fail.
    let out = failing_run(state.path(), &event("WrapUp", "s1", None));
    let cause = fs::remove_file(&stuck).unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}: {}. Set XDG_STATE_HOME to a writable folder (absolute path).",
            marker_dir(state.path()).display(),
            reason(&cause)
        ),
    );
    assert_eq!(
        second_line(&out),
        format!(
            "Cannot delete the old state file {}. Cause: {cause}.",
            stuck.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn an_expired_marker_in_a_read_only_folder_fails_until_the_folder_is_writable() {
    use std::os::unix::fs::PermissionsExt;

    let state = TempDir::new().unwrap();
    let dir = marker_dir(state.path());
    fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("expired");
    fs::File::create(&marker).unwrap();
    let when = SystemTime::now() - Duration::from_secs(31 * 60);
    fs::File::open(&marker).unwrap().set_modified(when).unwrap();

    // Without write permission on the folder, the expired marker cannot be removed.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let out = failing_run(state.path(), &event("WrapUp", "s1", None));
    let cause = fs::remove_file(&marker);
    // Restore the mode before any assertion, or the temporary folder cannot be removed.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let cause = cause.unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}. Run chmod u+rwx '{}'.",
            reason(&cause),
            dir.display()
        ),
    );
    assert_eq!(
        second_line(&out),
        format!(
            "Cannot delete the old state file {}. Cause: {cause}. Or set XDG_STATE_HOME to a writable folder (absolute path).",
            marker.display()
        )
    );

    // Once the folder is writable, the expired marker is removed and the call is blocked.
    let stdout = run(state.path(), &event("WrapUp", "s1", None));
    assert!(is_blocked(&stdout), "first call must block: {stdout}");
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_without_a_marker_fails_with_the_create_text() {
    use std::os::unix::fs::PermissionsExt;

    let state = TempDir::new().unwrap();
    let dir = marker_dir(state.path());
    fs::create_dir_all(&dir).unwrap();

    // Without write permission on the folder, no marker can be created.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let out = failing_run(state.path(), &event("WrapUp", "s1", None));
    let cause = fs::File::create_new(dir.join("probe"));
    // Restore the mode before any assertion, or the temporary folder cannot be removed.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let cause = cause.unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}. Run chmod u+rwx '{}'.",
            reason(&cause),
            dir.display()
        ),
    );
}

#[cfg(unix)]
#[test]
fn a_folder_without_a_search_bit_fails_with_the_read_text() {
    use std::os::unix::fs::PermissionsExt;

    let state = TempDir::new().unwrap();
    let dir = marker_dir(state.path());
    fs::create_dir_all(&dir).unwrap();
    fs::File::create(dir.join("one")).unwrap();

    // Mode 600 lists the folder but cannot read a marker in it.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o600)).unwrap();
    let out = failing_run(state.path(), &event("WrapUp", "s1", None));
    let cause = fs::metadata(dir.join("one"));
    // Restore the mode before any assertion, or the temporary folder cannot be removed.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let cause = cause.unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}. Run chmod u+rwx '{}'.",
            reason(&cause),
            dir.display()
        ),
    );
}

#[test]
fn a_session_id_too_long_for_a_file_name_fails_with_its_own_text() {
    let state = TempDir::new().unwrap();
    // The folder must exist, or the path fails before the file name is checked.
    fs::create_dir_all(marker_dir(state.path())).unwrap();
    let cause = fs::File::create_new(marker_dir(state.path()).join("s".repeat(300))).unwrap_err();
    let out = failing_run(state.path(), &event("WrapUp", &"s".repeat(300), None));
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}. Report it at https://github.com/tupe12334/rein-first/issues.",
            reason(&cause)
        ),
    );
}

#[cfg(unix)]
#[test]
fn a_read_only_state_home_without_a_state_folder_fails_with_the_if_it_exists_hint() {
    use std::os::unix::fs::PermissionsExt;

    let state = TempDir::new().unwrap();
    let dir = marker_dir(state.path());
    // Without write permission on XDG_STATE_HOME, the state folder cannot be created.
    fs::set_permissions(state.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let out = failing_run(state.path(), &event("WrapUp", "s1", None));
    let cause = fs::create_dir_all(&dir);
    // Restore the mode before any assertion, or the temporary folder cannot be removed.
    fs::set_permissions(state.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let cause = cause.unwrap_err();
    assert_skipped(
        &out,
        &format!(
            "check skipped, {}: {}. Set XDG_STATE_HOME to a writable folder (absolute path).",
            dir.display(),
            reason(&cause),
        ),
    );
    assert_eq!(
        second_line(&out),
        format!(
            "Cannot use {}. Cause: {cause}. Or run chmod u+rwx '{}' if it exists.",
            dir.display(),
            dir.display()
        )
    );
}
