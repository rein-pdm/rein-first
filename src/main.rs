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
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("--version" | "-V") => {
            println!("rein-first {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return;
        }
        Some(_) => {
            eprintln!("{USAGE}");
            std::process::exit(1);
        }
    }
    // Exit 1 is a non-blocking error: a broken hook must never lock the agent out.
    if let Err(e) = run() {
        eprintln!("rein-first: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Error> {
    let event = polyhook::read().map_err(Error::Event)?;
    let block = rein_first::check(&event)?;
    let mut out = io::stdout().lock();
    match block {
        Some(block) => polyhook::respond_to(&mut out, &block).map_err(Error::Reply)?,
        // Not `respond(approve)`: on Claude Code that is an explicit "allow", which
        // can skip the question to the user. Without the event, polyhook stays neutral.
        None => writeln!(
            out,
            "{}",
            serialize_response(&HookResponse::approve(), &event.caller)
        )
        .map_err(write_error)?,
    }
    // A reply that stays in the buffer is lost without an error, so flush it here.
    out.flush().map_err(write_error)
}

fn write_error(e: io::Error) -> Error {
    Error::Reply(format!("write error: {e}"))
}
