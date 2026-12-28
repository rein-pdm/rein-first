//! Agent hook: blocks the first time an agent is about to ask the user, and
//! tells it to try the rein programs first. The next time passes.

use std::io::{self, Write};

use polyhook::response::serialize_response;
use polyhook::types::HookResponse;
use rein_first::Error;

const USAGE: &str = "\
Agent hook: asks the agent once if it really needs the user.

Usage: rein-first    (reads the hook event as JSON on stdin)

Set it as a PreToolUse hook with the matcher \"WrapUp|AskUserQuestion\",
and as a Stop hook.";

fn main() {
    let result = match std::env::args_os().nth(1) {
        None => run(),
        Some(arg) => match arg.to_str() {
            Some("--version" | "-V") => {
                send(format!("rein-first {}\n", env!("CARGO_PKG_VERSION")).as_bytes())
            }
            Some("--help" | "-h") => send(format!("{USAGE}\n").as_bytes()),
            _ => Err(Error::UnknownArgument(arg)),
        },
    };
    // Exit 1 is a non-blocking error: a broken hook must never lock the agent out.
    if let Err(e) = result {
        eprintln!("rein-first: {e}");
        std::process::exit(1);
    }
}

/// Writes `text` to stdout. A failed write, such as a closed stdout, is an error.
fn send(text: &[u8]) -> Result<(), Error> {
    // A reply that stays in the buffer is lost without an error, so flush it here.
    let mut out = io::stdout().lock();
    out.write_all(text)
        .and_then(|()| out.flush())
        .map_err(Error::Reply)
}

fn run() -> Result<(), Error> {
    let event = polyhook::read().map_err(Error::Event)?;
    let block = rein_first::check(&event)?;
    let mut reply = Vec::new();
    match block {
        Some(block) => polyhook::respond_to(&mut reply, &block)
            .map_err(|e| Error::Reply(io::Error::other(e)))?,
        // Not `respond(approve)`: on Claude Code that is an explicit "allow", which
        // can skip the question to the user. Without the event, polyhook stays neutral.
        None => writeln!(
            reply,
            "{}",
            serialize_response(&HookResponse::approve(), &event.caller)
        )
        .map_err(Error::Reply)?,
    }
    send(&reply)
}
