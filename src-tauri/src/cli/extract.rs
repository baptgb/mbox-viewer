//! `--extract`, private (spec `docs/superpowers/specs/2026-12-06-cli-complete-design.md`). Not implemented yet.

use super::args::ExtractCmd;
use super::{CliError, Invocation, Reply};

pub fn run(invocation: &Invocation, command: &ExtractCmd) -> Result<Reply, CliError> {
    let _ = invocation;
    Err(CliError::Refused(format!(
        "{} is not implemented yet",
        command.flag()
    )))
}
