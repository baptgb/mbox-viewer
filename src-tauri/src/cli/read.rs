//! Read commands of v0.10 (`--count`, `--raw`, `--save-attachment`, `--suggest-senders`, `--list-archive`) (spec `docs/superpowers/specs/2026-12-06-cli-complete-design.md`). Not implemented yet.

use super::args::ReadCmd;
use super::{CliError, Invocation, Reply};

pub fn run(invocation: &Invocation, command: &ReadCmd) -> Result<Reply, CliError> {
    let _ = invocation;
    Err(CliError::Refused(format!(
        "{} is not implemented yet",
        command.flag()
    )))
}
