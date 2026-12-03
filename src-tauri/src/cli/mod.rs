//! Command line (`mbox-viewer --list-mailboxes`, `--search`, `--message`, `--thread`, `--labels`,
//! `--tags-and-folders`, and since v0.6 `--stats`, `--similar`, `--attachment-text`,
//! `--search-all`, `--export`, plus `--help` and `--version`).
//!
//! Contract: `docs/contracts.md`, "Command line (v0.5.1)" and "Surfaces (v0.6)". `main`
//! dispatches here before anything of Tauri, like `--mcp`, so it works while the app runs. The
//! data come from the same data directory as the app, through the read-only catalog of the MCP
//! server ([`crate::mcp::catalog`]), and the results are the JSON of the MCP tools
//! ([`crate::mcp::tools`], [`crate::mcp::insight`], [`crate::mcp::export_tool`]). There is no
//! token (the local user runs it) and no side effect on the app data: no indexing, no write to
//! the registry, the settings, the annotations or the logs, no instance lock and no audit line.
//! `--export` is the only command that writes: one file into the folder given by `--out`
//! (outside the data directory), never replacing a file without `--overwrite`.
//!
//! Exit codes: [`EXIT_OK`], [`EXIT_NOT_FOUND`] (mailbox or message not found, mailbox not
//! ready or unreadable), [`EXIT_USAGE`], [`EXIT_DATA_DIR`], [`EXIT_OUTPUT`].

pub mod args;
pub mod render;

use std::io::Write;

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

pub use args::{Command, Invocation, ProcessArgs, UsageError, parse_args, process_args};

use crate::error::AppError;
use crate::mcp::catalog::{ReadyMailbox, Registry, RegistryError, name_of, status_of};
use crate::mcp::export_tool::{self, ExportProblem};
use crate::mcp::insight;
use crate::mcp::paths::Dirs;
use crate::mcp::policy::{Code, ToolError};
use crate::mcp::sanitize::Hygiene;
use crate::mcp::tools::{self, Ctx, THREAD_MAX_LIMIT};
use crate::messages::ErrorCode;
use crate::state::MailboxMeta;

pub const EXIT_OK: i32 = 0;
/// A mailbox or a message was not found, or the mailbox is not ready or cannot be read.
pub const EXIT_NOT_FOUND: i32 = 1;
/// Bad arguments, or a mailbox name prefix that matches several mailboxes.
pub const EXIT_USAGE: i32 = 2;
/// The data directory or its registry (`mailboxes.json`) cannot be located or read.
pub const EXIT_DATA_DIR: i32 = 3;
/// The output cannot be written (disk full, for example), apart from a reader that went away.
pub const EXIT_OUTPUT: i32 = 4;

/// Program name in the messages.
const PROGRAM: &str = "mbox-viewer";

/// Error of a command, written to stderr as `mbox-viewer: <text>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    Usage(String),
    /// Several mailboxes match a name prefix: `(id, name, kind, path)` of each.
    Ambiguous {
        prefix: String,
        candidates: Vec<(String, String, String, String)>,
    },
    MailboxNotFound(String),
    MailboxNotReady {
        name: String,
        status: String,
    },
    MessageNotFound(u64),
    /// The index of a ready mailbox cannot be read (being swapped, corrupt).
    Unreadable(String),
    /// The annotations file (tags and folders) of a mailbox cannot be read.
    AnnotationsUnreadable(String),
    /// The message has no attachment with this index.
    AttachmentNotFound(usize),
    /// The command cannot be served for this data (nothing to export, message too large).
    Refused(String),
    /// The export file cannot be written (it exists, or a write failed).
    Output(String),
    DataDir(String),
    /// Meaning search without a usable model (local model, feature branch).
    Model(ErrorCode),
}

impl CliError {
    pub fn exit_code(&self) -> i32 {
        match self {
            CliError::Usage(_) | CliError::Ambiguous { .. } => EXIT_USAGE,
            CliError::MailboxNotFound(_)
            | CliError::MailboxNotReady { .. }
            | CliError::MessageNotFound(_)
            | CliError::Unreadable(_)
            | CliError::AnnotationsUnreadable(_)
            | CliError::AttachmentNotFound(_)
            | CliError::Model(_)
            | CliError::Refused(_) => EXIT_NOT_FOUND,
            CliError::Output(_) => EXIT_OUTPUT,
            CliError::DataDir(_) => EXIT_DATA_DIR,
        }
    }

    /// Text after `mbox-viewer: ` (coded errors of `docs/messages.md` as `<code>: <message>`).
    pub fn text(&self) -> String {
        match self {
            CliError::Usage(message) => {
                format!("{message}\nRun \"{PROGRAM} --help\" for the usage.")
            }
            CliError::Ambiguous { prefix, candidates } => {
                let mut text = format!("\"{prefix}\" matches several mailboxes:\n");
                for (id, name, kind, path) in candidates {
                    text.push_str(&format!("  {id}  {name}  ({kind}, {path})\n"));
                }
                text.push_str("Pass the id of one of them or a longer start of its name.");
                text
            }
            CliError::MailboxNotFound(arg) => format!(
                "{}\nRun \"{PROGRAM} --list-mailboxes\" for the ids and names.",
                AppError::MailboxNotFound(arg.clone())
            ),
            CliError::MailboxNotReady { name, status } => {
                let params =
                    crate::messages::params([("name", name.clone()), ("status", status.clone())]);
                format!(
                    "{}: {}\nOpen Mbox Viewer so that it can index the mailbox again.",
                    ErrorCode::MailboxNotReady.as_str(),
                    ErrorCode::MailboxNotReady.render(&params)
                )
            }
            CliError::Model(code) => format!(
                "{}: {}",
                code.as_str(),
                code.render(&crate::messages::Params::new())
            ),
            CliError::MessageNotFound(id) => format!(
                "{}\nRun \"{PROGRAM} --search\" for the message ids of the mailbox.",
                AppError::MessageNotFound(*id)
            ),
            CliError::Unreadable(name) => format!(
                "the index of mailbox \"{name}\" cannot be read right now. Retry in a moment, or \
                 open Mbox Viewer so that it can index the mailbox again."
            ),
            CliError::AnnotationsUnreadable(name) => format!(
                "the tags and folders of mailbox \"{name}\" cannot be read. Open the mailbox in \
                 Mbox Viewer to repair them."
            ),
            CliError::AttachmentNotFound(index) => format!(
                "{}\nRun \"{PROGRAM} --message\" for the attachments of the message and their \
                 indexes.",
                AppError::AttachmentNotFound(*index)
            ),
            CliError::Refused(message) | CliError::Output(message) | CliError::DataDir(message) => {
                message.clone()
            }
        }
    }
}

/// Bounded single-line form of a user or mail string in a message.
fn clean(text: &str) -> String {
    Hygiene::default().line(text, 200)
}

/// Writes `mbox-viewer: <text>` to `err`. A failure is ignored (`eprintln!` would panic when
/// stderr is a closed pipe).
fn say(err: &mut dyn Write, text: &str) {
    let _ = writeln!(err, "{PROGRAM}: {text}");
}

/// Writes a usage error to stderr and returns [`EXIT_USAGE`].
pub fn usage_error(error: &UsageError) -> i32 {
    report(&CliError::Usage(error.0.clone()))
}

/// A command flag followed by a non-Unicode argument ([`ProcessArgs::NotUnicode`]): the error
/// of that command (`--mcp` and `--export-mcpb` keep their own prefix and exit code).
pub fn not_unicode(flag: &str) -> i32 {
    if flag == "--mcp" {
        crate::mcp::startup_error(args::NOT_UNICODE)
    } else if flag == crate::mcp::bundle::EXPORT_FLAG {
        crate::mcp::bundle::export_error(args::NOT_UNICODE)
    } else {
        usage_error(&UsageError(args::NOT_UNICODE.to_string()))
    }
}

fn report(error: &CliError) -> i32 {
    crate::mcp::attach_parent_console();
    say(&mut std::io::stderr().lock(), &error.text());
    error.exit_code()
}

/// Runs a parsed command line and returns the process exit code.
pub fn run(invocation: &Invocation) -> i32 {
    crate::mcp::attach_parent_console();
    let rendered = match execute(invocation) {
        Ok(rendered) => rendered,
        Err(error) => return report(&error),
    };
    finish(
        &rendered,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    )
}

/// Writes a result (stderr lines first, then stdout) and returns the exit code.
fn finish(rendered: &render::Rendered, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    for line in &rendered.stderr {
        say(err, line);
    }
    match out
        .write_all(rendered.stdout.as_bytes())
        .and_then(|()| out.flush())
    {
        Ok(()) => EXIT_OK,
        // `mbox-viewer --search … | head`: the reader went away, which is not an error.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => EXIT_OK,
        Err(e) => {
            say(err, &format!("cannot write the output: {e}"));
            EXIT_OUTPUT
        }
    }
}

/// Data directory and registry of a data command.
fn load(invocation: &Invocation) -> Result<(Ctx, Registry), CliError> {
    let dirs = Dirs::resolve(invocation.data_dir.as_deref())
        .ok_or_else(|| CliError::DataDir("cannot locate the user data directory".to_string()))?;
    let registry = Registry::try_load(&dirs.data).map_err(|e| match e {
        RegistryError::Unreadable { .. } => {
            CliError::DataDir(format!("the data directory cannot be read: {e}"))
        }
        RegistryError::Corrupt { .. } => CliError::DataDir(format!(
            "the list of mailboxes cannot be read: {e}. Open Mbox Viewer to rebuild it."
        )),
    })?;
    Ok((
        Ctx {
            dirs,
            token: String::new(),
            written: Default::default(),
        },
        registry,
    ))
}

/// Runs a command and renders its result (text or JSON). Help and version read nothing.
pub fn execute(invocation: &Invocation) -> Result<render::Rendered, CliError> {
    let command = &invocation.command;
    let (value, renderer): (Value, fn(&Value) -> render::Rendered) = match command {
        Command::Help => {
            return Ok(render::Rendered {
                stdout: help_text(),
                stderr: Vec::new(),
            });
        }
        Command::Version => {
            return Ok(render::Rendered {
                stdout: format!("{PROGRAM} {}\n", env!("CARGO_PKG_VERSION")),
                stderr: Vec::new(),
            });
        }
        Command::ListMailboxes => {
            let (ctx, registry) = load(invocation)?;
            let items: Vec<Value> = registry
                .entries()
                .iter()
                .map(|meta| tools::mailbox_item(&ctx, meta))
                .collect();
            (json!({ "mailboxes": items }), render::mailboxes)
        }
        Command::Search {
            mailbox,
            query,
            limit,
            offset,
            sort,
            mode,
        } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = tools::search_view(&mailbox, query, *offset, *limit, *sort, *mode, false)
                .map_err(|e| from_tool(&ctx, &mailbox, e, None))?;
            (value, render::search)
        }
        Command::Message {
            mailbox,
            id,
            max_chars,
        } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = tools::message_json(&mailbox, *id, *max_chars)
                .map_err(|e| from_tool(&ctx, &mailbox, e, Some(*id)))?;
            (tools::fit_response(value), render::message)
        }
        Command::Thread { mailbox, id } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = tools::thread_view(&mailbox, *id, THREAD_MAX_LIMIT)
                .map_err(|e| from_tool(&ctx, &mailbox, e, Some(*id)))?;
            (value, render::thread)
        }
        Command::Labels { mailbox } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            // Every label: the 100-label cap of the MCP tool is a token budget.
            let value = tools::labels_view(&mailbox, usize::MAX)
                .map_err(|e| from_tool(&ctx, &mailbox, e, None))?;
            (value, render::labels)
        }
        Command::TagsAndFolders { mailbox } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = tools::tags_and_folders_view(&mailbox);
            if value.get("unavailable").and_then(Value::as_bool) == Some(true) {
                return Err(CliError::AnnotationsUnreadable(clean(&mailbox.name)));
            }
            (tools::fit_response(value), render::tags_and_folders)
        }
        Command::Stats {
            mailbox,
            query,
            group_by,
            limit,
        } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = insight::statistics_view(&mailbox, query, *group_by, *limit)
                .map_err(|e| from_tool(&ctx, &mailbox, e, None))?;
            (value, render::stats)
        }
        Command::Similar { mailbox, id, limit } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = insight::similar_view(&mailbox, *id, *limit, false)
                .map_err(|e| from_tool(&ctx, &mailbox, e, Some(*id)))?;
            (value, render::similar)
        }
        Command::AttachmentText {
            mailbox,
            id,
            index,
            max_chars,
        } => {
            let (ctx, registry) = load(invocation)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let value = insight::attachment_text_view(&mailbox, *id, *index, *max_chars)
                .map_err(|e| attachment_error(&ctx, &mailbox, e, *id, *index))?;
            (value, render::attachment_text)
        }
        Command::SearchAll {
            query,
            limit,
            offset,
            sort,
            mode,
        } => {
            let (ctx, registry) = load(invocation)?;
            let metas: Vec<&MailboxMeta> = registry.entries().iter().collect();
            let (ready, skipped) = insight::open_all(&ctx.dirs.data, &metas);
            let value = insight::search_all_view(
                &ready,
                skipped,
                query,
                *offset,
                *limit,
                (*sort, *mode),
                false,
            )
            .map_err(|e| {
                model_error(&e).unwrap_or_else(|| {
                    CliError::Refused(
                        "the indexes of the mailboxes cannot be read right now. Retry in a moment."
                            .to_string(),
                    )
                })
            })?;
            (value, render::search_all)
        }
        Command::Export {
            mailbox,
            selection,
            format,
            out,
            file_name,
            overwrite,
        } => {
            let (ctx, registry) = load(invocation)?;
            let dir = export_dir(&ctx, out)?;
            let mailbox = open(&ctx, &registry, mailbox)?;
            let name = export_tool::export_name(file_name.as_deref(), *format, &mailbox.name)
                .map_err(|sentence| CliError::Usage(format!("--file-name: {sentence}")))?;
            let dest = dir.join(&name);
            if dest.is_dir() {
                return Err(CliError::Output(format!(
                    "{} is a folder: choose another --file-name",
                    dest.display()
                )));
            }
            let plan = export_tool::plan(&mailbox, selection)
                .map_err(|p| export_error(&ctx, &mailbox, p, &dest))?;
            refuse_mailbox_source(&ctx, &registry, &dest)?;
            let outcome = export_tool::write(
                &mailbox,
                &plan.ids,
                *format,
                &dest,
                *overwrite,
                crate::export::MAX_EXPORT_BYTES,
            )
            .map_err(|p| export_error(&ctx, &mailbox, p, &dest))?;
            (
                export_tool::result_json(&outcome, &name, *format, &plan),
                render::export,
            )
        }
    };
    if invocation.json {
        let mut stdout = serde_json::to_string_pretty(&value)
            .map_err(|e| CliError::Unreadable(format!("JSON output failed: {e}")))?;
        stdout.push('\n');
        // Search warnings (and skipped mailboxes, unknown ids) reach stderr in both modes; the
        // document also lists them.
        return Ok(render::Rendered {
            stdout,
            stderr: render::notes(&value),
        });
    }
    Ok(renderer(&value))
}

/// Comparable form of a mailbox name: NFC (file names are often decomposed, terminals send
/// composed text), then lowercase.
fn comparable(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// Mailbox of `arg`: an exact id, else the unique mailbox whose name equals `arg`
/// (case-insensitive, Unicode normalized), else the unique mailbox whose name starts with `arg`.
pub fn resolve_mailbox<'r>(registry: &'r Registry, arg: &str) -> Result<&'r MailboxMeta, CliError> {
    if let Some(meta) = registry.get(arg) {
        return Ok(meta);
    }
    let wanted = comparable(arg);
    let named: Vec<(&MailboxMeta, String)> = registry
        .entries()
        .iter()
        .map(|meta| (meta, comparable(&name_of(meta))))
        .collect();
    let exact: Vec<&MailboxMeta> = named
        .iter()
        .filter(|(_, n)| *n == wanted)
        .map(|(m, _)| *m)
        .collect();
    let matches = if exact.is_empty() {
        named
            .iter()
            .filter(|(_, n)| n.starts_with(&wanted))
            .map(|(m, _)| *m)
            .collect()
    } else {
        exact
    };
    match matches.as_slice() {
        [] => Err(CliError::MailboxNotFound(clean(arg))),
        [one] => Ok(one),
        several => Err(CliError::Ambiguous {
            prefix: clean(arg),
            candidates: several
                .iter()
                .map(|m| {
                    let kind = serde_json::to_value(m.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_default();
                    (m.id.clone(), clean(&name_of(m)), kind, clean(&m.path))
                })
                .collect(),
        }),
    }
}

/// Opens a ready mailbox for one command.
fn open(ctx: &Ctx, registry: &Registry, arg: &str) -> Result<ReadyMailbox, CliError> {
    let meta = resolve_mailbox(registry, arg)?;
    let not_ready = |status: &str| CliError::MailboxNotReady {
        name: clean(&name_of(meta)),
        status: status.to_string(),
    };
    let status = status_of(&ctx.dirs.data, meta);
    if status != "ready" {
        return Err(not_ready(status));
    }
    ReadyMailbox::open(&ctx.dirs.data, meta).map_err(|e| match e.code {
        Code::MailboxNotReady => not_ready(current_status(ctx, meta)),
        _ => CliError::Unreadable(clean(&name_of(meta))),
    })
}

/// Status after a failed read: `indexing` when the catalog still says `ready` (an index being
/// swapped into place).
fn current_status(ctx: &Ctx, meta: &MailboxMeta) -> &'static str {
    match status_of(&ctx.dirs.data, meta) {
        "ready" => "indexing",
        status => status,
    }
}

/// Error of a meaning search without a usable model (`model_not_installed` or
/// `model_unreadable`, exit code 1); `None` for any other error.
fn model_error(error: &ToolError) -> Option<CliError> {
    match error.code {
        Code::ModelNotInstalled => Some(CliError::Model(ErrorCode::ModelNotInstalled)),
        Code::ModelUnreadable => Some(CliError::Model(ErrorCode::ModelUnreadable)),
        _ => None,
    }
}

fn from_tool(ctx: &Ctx, mailbox: &ReadyMailbox, error: ToolError, id: Option<u64>) -> CliError {
    if let Some(e) = model_error(&error) {
        return e;
    }
    match (error.code, id) {
        (Code::NotFound, Some(id)) => CliError::MessageNotFound(id),
        (Code::MailboxNotReady, _) => CliError::MailboxNotReady {
            name: clean(&mailbox.name),
            status: current_status(ctx, &mailbox.meta).to_string(),
        },
        _ => CliError::Unreadable(clean(&mailbox.name)),
    }
}

/// Error of `--attachment-text`: an unknown attachment of an existing message is not an unknown
/// message.
fn attachment_error(
    ctx: &Ctx,
    mailbox: &ReadyMailbox,
    error: ToolError,
    id: u64,
    index: usize,
) -> CliError {
    match error.code {
        Code::NotFound => match mailbox.index.summary(id) {
            Ok(Some(_)) => CliError::AttachmentNotFound(index),
            _ => CliError::MessageNotFound(id),
        },
        Code::InvalidArgument => CliError::Refused(format!(
            "message {id} is larger than {} MiB, too large to read its attachments here. Open it \
             in Mbox Viewer.",
            crate::state::MAX_ATTACHMENT_SCAN_BYTES / (1024 * 1024)
        )),
        _ => from_tool(ctx, mailbox, error, Some(id)),
    }
}

/// Canonical `--out` folder: an existing folder outside the data directory of the app.
fn export_dir(ctx: &Ctx, out: &std::path::Path) -> Result<std::path::PathBuf, CliError> {
    let shown = clean(&out.to_string_lossy());
    let dir = std::fs::canonicalize(out)
        .ok()
        .filter(|d| d.is_dir())
        .ok_or_else(|| {
            CliError::Usage(format!("--out must be an existing folder (got {shown})"))
        })?;
    for app_dir in [&ctx.dirs.data, &ctx.dirs.logs] {
        if let Ok(app_dir) = std::fs::canonicalize(app_dir)
            && dir.starts_with(&app_dir)
        {
            return Err(CliError::Usage(format!(
                "--out cannot be inside the data folder of Mbox Viewer (got {shown})"
            )));
        }
    }
    Ok(dir)
}

/// Refuses an export file that would replace the mail of a registered mailbox, or that lies
/// inside the source folder of a folder mailbox, whatever `--overwrite` says
/// ([`crate::export::destination_conflict`]).
fn refuse_mailbox_source(
    ctx: &Ctx,
    registry: &Registry,
    dest: &std::path::Path,
) -> Result<(), CliError> {
    let sources = tools::protected_sources(&ctx.dirs.data, registry);
    match crate::export::destination_conflict(dest, &sources) {
        None => Ok(()),
        Some((crate::export::DestinationConflict::SourceFile, source)) => {
            Err(CliError::Refused(format!(
                "{} is the mail of a mailbox that Mbox Viewer opened (\"{}\"), and an export \
                 never replaces mail, even with --overwrite: choose another --file-name or --out",
                clean(&dest.to_string_lossy()),
                clean(&source.name)
            )))
        }
        Some((crate::export::DestinationConflict::InsideSourceFolder, source)) => {
            Err(CliError::Refused(format!(
                "--out is inside a folder of messages that Mbox Viewer opened (\"{}\"), and an \
                 export never writes into the mail: choose another --out folder",
                clean(&source.name)
            )))
        }
    }
}

fn export_error(
    ctx: &Ctx,
    mailbox: &ReadyMailbox,
    problem: ExportProblem,
    dest: &std::path::Path,
) -> CliError {
    let max = crate::export::MAX_EXPORT_MESSAGES;
    match problem {
        ExportProblem::TooMany(Some(count)) => CliError::Usage(format!(
            "the selection has {count} messages, more than the {max} one export can hold: narrow \
             the query (for example with after: and before:) and export in several files"
        )),
        ExportProblem::TooMany(None) => CliError::Usage(format!(
            "the selection has more than the {max} messages one export can hold: narrow the query"
        )),
        ExportProblem::TooLarge(_) => CliError::Usage(format!(
            "the selected messages exceed {} GiB, the most one export can hold: narrow the \
             selection and export in several files",
            crate::export::MAX_EXPORT_BYTES / (1024 * 1024 * 1024)
        )),
        ExportProblem::Exists(_) => CliError::Output(format!(
            "{} already exists: pass --overwrite to replace it, or choose another --file-name",
            dest.display()
        )),
        ExportProblem::UnknownIds => CliError::Refused(format!(
            "none of the given ids exists in mailbox \"{}\", so nothing was exported. Run \
             \"{PROGRAM} --search\" for the message ids.",
            clean(&mailbox.name)
        )),
        ExportProblem::NoMatch => {
            CliError::Refused("no message matches the query, so nothing was exported".to_string())
        }
        ExportProblem::UnknownFolder(reference) => CliError::Refused(format!(
            "mailbox \"{}\" has no folder named \"{}\", so nothing was exported. Run \
             \"{PROGRAM} --tags-and-folders\" for the folder names.",
            clean(&mailbox.name),
            clean(&reference)
        )),
        ExportProblem::EmptyFolder => {
            CliError::Refused("the folder has no messages, so nothing was exported".to_string())
        }
        ExportProblem::Tool(e) if e.code == Code::Internal => CliError::Output(format!(
            "the export to {} failed. Check the folder and retry.",
            dest.display()
        )),
        ExportProblem::Tool(e) => from_tool(ctx, mailbox, e, None),
    }
}

/// `--help`.
pub fn help_text() -> String {
    let data_dir = if cfg!(debug_assertions) {
        "\nThis debug build also accepts --data-dir <path> to read another data directory.\n"
    } else {
        ""
    };
    format!(
        "Mbox Viewer {version} command line

Usage:
  {PROGRAM} --list-mailboxes [--json]
  {PROGRAM} --search <mailbox> [<query>] [--limit N] [--offset N] [--sort ORDER]
            [--mode MODE] [--json]
  {PROGRAM} --search-all [<query>] [--limit N] [--offset N] [--sort ORDER] [--mode MODE]
            [--json]
  {PROGRAM} --message <mailbox> <id> [--max-chars N] [--json]
  {PROGRAM} --thread <mailbox> <id> [--json]
  {PROGRAM} --attachment-text <mailbox> <id> <index> [--max-chars N] [--json]
  {PROGRAM} --similar <mailbox> <id> [--limit N] [--json]
  {PROGRAM} --stats <mailbox> [<query>] --group-by GROUP [--limit N] [--json]
  {PROGRAM} --labels <mailbox> [--json]
  {PROGRAM} --tags-and-folders <mailbox> [--json]
  {PROGRAM} --export <mailbox> (--query <query> | --ids <id,id,...> | --folder <folder>)
            --out <folder>
            [--format FORMAT] [--file-name NAME] [--overwrite] [--json]
  {PROGRAM} --help
  {PROGRAM} --version

Arguments:
  <mailbox>    Use the id shown by --list-mailboxes or the start of the mailbox name.
               Case does not matter.
  <query>      Use the syntax of the app search box, such as
               'from:alice has:attachment after:2024/01/01'. An empty query matches
               every message. Several words are joined with spaces.
  <id>         Use a message id shown by --search.
  <index>      Use an attachment index shown by --message.

Options:
  --limit N        Sets how many results are shown: 1 to {max_limit} for --search and
                   --search-all (default {default_limit}), 1 to {max_similar} for --similar (default
                   {default_similar}), 1 to {max_stats} for --stats (default {default_stats}).
  --offset N       Skips this many results first (0 to {max_offset}, default 0).
  --sort ORDER     Orders the results by date_desc (the default), date_asc or relevance.
  --mode MODE      Matches the query by keyword (the default), semantic (by meaning, in any
                   language) or hybrid (keywords, then meaning). The semantic and hybrid
                   modes need the meaning search model installed in the app.
  --max-chars N    Limits the text to N characters: {min_chars} to {max_chars} for --message
                   (default {max_chars}), {min_att} to {max_att} for --attachment-text
                   (default {default_att}).
  --group-by GROUP Counts the messages by sender, domain, month, label or weekday
                   (months and weekdays in local time, weekdays from 1 for Monday to 7 for Sunday).
  --query QUERY    Exports every message matching the query (an empty query selects all).
  --ids LIST       Exports the messages with these ids, separated by commas.
  --folder FOLDER  Exports the messages of this folder, given by id or name.
  --out FOLDER     Writes the export into this existing folder.
  --format FORMAT  Exports one mbox file (mbox, the default) or a zip of .eml files (eml_zip).
  --file-name NAME Names the export file. The default is '<mailbox name> export'.
  --overwrite      Replaces an export file of the same name.
  --json           Prints the result as JSON with the shapes of the MCP tools.
  --               Ends the options, so that a query word can start with --.
{data_dir}
The command line reads the mailboxes indexed by the app and never changes them. Only --export
writes, one file into the --out folder. It works while the app is open. A mailbox must be
indexed by the app before it can be searched. An export holds at most {max_export} messages.

Exit codes:
  0  The command succeeded.
  1  The mailbox, the message or the attachment was not found, the mailbox is not
     ready, its index or its tags and folders cannot be read, nothing matches
     the export, or the meaning search model is not installed.
  2  The arguments are wrong, or a name matches several mailboxes.
  3  The data directory of the app cannot be read.
  4  The output or the export file cannot be written, for example because the
     disk is full or the file exists.
",
        version = env!("CARGO_PKG_VERSION"),
        max_limit = args::SEARCH_MAX_LIMIT,
        default_limit = args::SEARCH_DEFAULT_LIMIT,
        max_offset = tools::SEARCH_MAX_OFFSET,
        min_chars = tools::MESSAGE_MIN_CHARS,
        max_chars = tools::MESSAGE_MAX_CHARS,
        max_similar = crate::index::MAX_SIMILAR_LIMIT,
        default_similar = insight::SIMILAR_DEFAULT_LIMIT,
        max_stats = crate::index::MAX_STATS_LIMIT,
        default_stats = crate::index::DEFAULT_STATS_LIMIT,
        min_att = insight::ATTACHMENT_MIN_CHARS,
        max_att = insight::ATTACHMENT_MAX_CHARS,
        default_att = insight::ATTACHMENT_DEFAULT_CHARS,
        max_export = crate::export::MAX_EXPORT_MESSAGES,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(entries: &[(&str, &str)]) -> (tempfile::TempDir, Registry) {
        let tmp = tempfile::tempdir().expect("tmp");
        let list: Vec<Value> = entries
            .iter()
            .map(|(id, path)| {
                json!({ "id": id, "path": path, "size_bytes": 1, "modified_at": 1, "message_count": 1,
                        "error_count": 0, "indexed_at": 1, "app_version": "0.5.1" })
            })
            .collect();
        std::fs::write(
            tmp.path().join(crate::state::REGISTRY_FILE),
            Value::Array(list).to_string(),
        )
        .expect("write");
        let loaded = Registry::try_load(tmp.path()).expect("registry");
        (tmp, loaded)
    }

    #[test]
    fn mailboxes_resolve_by_id_exact_name_or_unique_prefix() {
        let (_tmp, reg) = registry(&[
            ("0000000000000001", "/m/Archive.mbox"),
            ("0000000000000002", "/m/archive-2019.mbox"),
            ("0000000000000003", "/m/Work.mbox"),
        ]);
        let id = |arg: &str| resolve_mailbox(&reg, arg).map(|m| m.id.clone());
        assert_eq!(id("0000000000000003"), Ok("0000000000000003".into()));
        assert_eq!(id("wo"), Ok("0000000000000003".into()));
        assert_eq!(id("WORK"), Ok("0000000000000003".into()));
        // An exact name wins over the longer names it is a prefix of.
        assert_eq!(id("archive"), Ok("0000000000000001".into()));
        assert_eq!(id("archive-"), Ok("0000000000000002".into()));
        let Err(CliError::Ambiguous { candidates, .. }) = resolve_mailbox(&reg, "arch") else {
            panic!("ambiguous expected");
        };
        let ids: Vec<&str> = candidates.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(ids, ["0000000000000001", "0000000000000002"]);
        assert_eq!(
            id("nothing"),
            Err(CliError::MailboxNotFound("nothing".into()))
        );
    }

    #[test]
    fn mailbox_names_match_across_unicode_normalization() {
        // A decomposed (NFD) file name, as written by macOS HFS+ or some unzip tools.
        let (_tmp, reg) = registry(&[
            ("0000000000000001", "/m/Boi\u{302}te.mbox"),
            ("0000000000000002", "/m/Work.mbox"),
        ]);
        let id = |arg: &str| resolve_mailbox(&reg, arg).map(|m| m.id.clone());
        // The terminal sends the composed (NFC) form.
        assert_eq!(id("Bo\u{ee}te"), Ok("0000000000000001".into()));
        assert_eq!(id("BO\u{ce}"), Ok("0000000000000001".into()));
        assert_eq!(id("boi\u{302}te"), Ok("0000000000000001".into()));
    }

    /// Writer failing with `kind`.
    struct Failing(std::io::ErrorKind);

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(self.0))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::from(self.0))
        }
    }

    #[test]
    fn output_failures_have_their_own_exit_code_and_never_panic() {
        let rendered = || render::Rendered {
            stdout: "x\n".into(),
            stderr: vec!["warning: w: m".into()],
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(finish(&rendered(), &mut out, &mut err), EXIT_OK);
        assert_eq!(out, b"x\n");
        assert_eq!(err, b"mbox-viewer: warning: w: m\n");
        // A reader that went away: success. A closed stderr: no panic.
        let broken = std::io::ErrorKind::BrokenPipe;
        assert_eq!(
            finish(&rendered(), &mut Failing(broken), &mut Failing(broken)),
            EXIT_OK
        );
        // Another write failure (disk full): its own code, not the data directory one.
        let mut err = Vec::new();
        assert_eq!(
            finish(
                &rendered(),
                &mut Failing(std::io::ErrorKind::Other),
                &mut err
            ),
            EXIT_OUTPUT
        );
        assert!(String::from_utf8_lossy(&err).contains("cannot write the output"));
        assert_eq!(
            finish(
                &rendered(),
                &mut Failing(std::io::ErrorKind::Other),
                &mut Failing(broken)
            ),
            EXIT_OUTPUT
        );
        assert_ne!(EXIT_OUTPUT, EXIT_DATA_DIR);
    }

    #[test]
    fn errors_carry_their_exit_codes_and_coded_texts() {
        let not_ready = CliError::MailboxNotReady {
            name: "Work".into(),
            status: "stale".into(),
        };
        assert_eq!(not_ready.exit_code(), EXIT_NOT_FOUND);
        assert!(
            not_ready
                .text()
                .starts_with("mailbox_not_ready: mailbox \"Work\" is not ready (stale)\n")
        );
        assert!(
            CliError::MailboxNotFound("x".into())
                .text()
                .starts_with("mailbox not found: x\n")
        );
        assert!(
            CliError::MessageNotFound(9)
                .text()
                .starts_with("message not found: 9\n")
        );
        assert_eq!(CliError::MessageNotFound(9).exit_code(), EXIT_NOT_FOUND);
        assert_eq!(CliError::Usage("bad".into()).exit_code(), EXIT_USAGE);
        assert_eq!(
            CliError::Ambiguous {
                prefix: "a".into(),
                candidates: vec![]
            }
            .exit_code(),
            EXIT_USAGE
        );
        assert_eq!(CliError::DataDir("x".into()).exit_code(), EXIT_DATA_DIR);
    }

    #[test]
    fn a_meaning_search_without_the_model_is_a_coded_error_with_exit_code_1() {
        let missing = model_error(&ToolError::model_not_installed()).expect("model error");
        assert_eq!(missing.exit_code(), EXIT_NOT_FOUND);
        assert_eq!(
            missing.text(),
            "model_not_installed: The meaning search model is not installed: install it in \
             Settings"
        );
        let broken = model_error(&ToolError::model_unreadable()).expect("model error");
        assert!(
            broken.text().starts_with("model_unreadable: "),
            "{}",
            broken.text()
        );
        assert!(model_error(&ToolError::internal()).is_none());
        assert!(help_text().contains("--mode MODE"));
    }

    #[test]
    fn help_and_version_need_no_data_directory() {
        let run = |command| {
            execute(&Invocation {
                command,
                json: false,
                data_dir: None,
            })
        };
        let help = run(Command::Help).expect("help").stdout;
        for flag in [
            "--list-mailboxes",
            "--search",
            "--message",
            "--thread",
            "--labels",
            "--tags-and-folders",
            "--json",
            "--stats",
            "--similar",
            "--attachment-text",
            "--export",
            "--search-all",
            "--group-by",
            "--overwrite",
        ] {
            assert!(help.contains(flag), "{flag}");
        }
        assert!(!help.contains('\u{2014}'));
        assert_eq!(
            run(Command::Version).expect("version").stdout,
            format!("mbox-viewer {}\n", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn a_corrupt_registry_is_a_data_directory_error() {
        let tmp = tempfile::tempdir().expect("tmp");
        std::fs::write(tmp.path().join(crate::state::REGISTRY_FILE), "[{").expect("write");
        let result = execute(&Invocation {
            command: Command::ListMailboxes,
            json: true,
            data_dir: Some(tmp.path().to_path_buf()),
        });
        assert_eq!(result.map_err(|e| e.exit_code()), Err(EXIT_DATA_DIR));
        // No data directory at all (app never started): no mailbox, no error, nothing created.
        let missing = tmp.path().join("missing");
        let listed = execute(&Invocation {
            command: Command::ListMailboxes,
            json: true,
            data_dir: Some(missing.clone()),
        })
        .expect("list");
        let value: Value = serde_json::from_str(&listed.stdout).expect("json");
        assert_eq!(value, json!({ "mailboxes": [] }));
        assert!(!missing.exists());
    }
}
