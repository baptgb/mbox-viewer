//! Mailbox commands (`--index`, `--update`, `--reindex`, `--remove`, `--embed`), exclusive (spec `docs/superpowers/specs/2026-12-06-cli-complete-design.md`). Not implemented yet.

use super::args::MailboxesCmd;
use super::{CliError, Invocation, Reply};

pub fn run(invocation: &Invocation, command: &MailboxesCmd) -> Result<Reply, CliError> {
    let _ = invocation;
    Err(CliError::Refused(format!(
        "{} is not implemented yet",
        command.flag()
    )))
}
