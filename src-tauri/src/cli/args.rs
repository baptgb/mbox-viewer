//! Argument parsing of the command line mode. The command flag must be `argv[1]`; its
//! positional arguments and options follow in any order, `--` ends the options. An option
//! taking a value accepts `--name value` and `--name=value`.

use std::path::PathBuf;

use crate::export::{ExportFormat, MAX_EXPORT_MESSAGES};
use crate::index::{
    DEFAULT_STATS_LIMIT, GroupBy, MAX_SIMILAR_LIMIT, MAX_STATS_LIMIT, SearchMode, SortOrder,
};
use crate::mcp::export_tool::{Selection, format_of};
use crate::mcp::insight::{
    ATTACHMENT_DEFAULT_CHARS, ATTACHMENT_MAX_CHARS, ATTACHMENT_MIN_CHARS, SIMILAR_DEFAULT_LIMIT,
    group_by_of,
};
use crate::mcp::tools::{MAX_QUERY_CHARS, MESSAGE_MAX_CHARS, MESSAGE_MIN_CHARS, SEARCH_MAX_OFFSET};

/// Bounds and default of `--search --limit` (pages above the index cap are fetched in chunks).
pub const SEARCH_MIN_LIMIT: usize = 1;
pub const SEARCH_MAX_LIMIT: usize = 1000;
pub const SEARCH_DEFAULT_LIMIT: usize = 50;

/// Flags handled before this module by `main` (`--mcp`, `--export-mcpb`): never a CLI command.
const RESERVED: [&str; 2] = ["--mcp", crate::mcp::bundle::EXPORT_FLAG];

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    ListMailboxes,
    Search {
        mailbox: String,
        query: String,
        limit: usize,
        offset: usize,
        sort: SortOrder,
        /// `--mode` (local model, feature branch); `keyword` by default.
        mode: SearchMode,
    },
    Message {
        mailbox: String,
        id: u64,
        max_chars: u64,
    },
    Thread {
        mailbox: String,
        id: u64,
    },
    Labels {
        mailbox: String,
    },
    TagsAndFolders {
        mailbox: String,
    },
    /// `--stats` (v0.6): message counts of a query grouped by `group_by`.
    Stats {
        mailbox: String,
        query: String,
        group_by: GroupBy,
        limit: usize,
    },
    /// `--similar` (v0.6).
    Similar {
        mailbox: String,
        id: u64,
        limit: usize,
    },
    /// `--attachment-text` (v0.6).
    AttachmentText {
        mailbox: String,
        id: u64,
        index: usize,
        max_chars: u64,
    },
    /// `--export` (v0.6): the only command that writes, one file into `out`.
    Export {
        mailbox: String,
        selection: Selection,
        format: ExportFormat,
        out: PathBuf,
        file_name: Option<String>,
        overwrite: bool,
    },
    /// `--search-all` (v0.6): one query over every registered mailbox.
    SearchAll {
        query: String,
        limit: usize,
        offset: usize,
        sort: SortOrder,
        /// `--mode` (local model, feature branch); `keyword` by default.
        mode: SearchMode,
    },
}

/// A parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub command: Command,
    /// `--json`: print the result as JSON (shapes of the MCP tools).
    pub json: bool,
    /// `--data-dir <path>` (debug builds only: integration tests).
    pub data_dir: Option<PathBuf>,
}

/// A usage error: the message for stderr (exit code 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn usage(message: impl Into<String>) -> UsageError {
    UsageError(message.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Help,
    Version,
    ListMailboxes,
    Search,
    Message,
    Thread,
    Labels,
    TagsAndFolders,
    Stats,
    Similar,
    AttachmentText,
    Export,
    SearchAll,
}

const COMMANDS: [(&str, Kind); 13] = [
    ("--help", Kind::Help),
    ("--version", Kind::Version),
    ("--list-mailboxes", Kind::ListMailboxes),
    ("--search", Kind::Search),
    ("--message", Kind::Message),
    ("--thread", Kind::Thread),
    ("--labels", Kind::Labels),
    ("--tags-and-folders", Kind::TagsAndFolders),
    ("--stats", Kind::Stats),
    ("--similar", Kind::Similar),
    ("--attachment-text", Kind::AttachmentText),
    ("--export", Kind::Export),
    ("--search-all", Kind::SearchAll),
];

/// Options taking a value, with the commands they apply to (empty: every data command).
const VALUE_OPTIONS: [(&str, &[Kind]); 13] = [
    (
        "--limit",
        &[Kind::Search, Kind::Stats, Kind::Similar, Kind::SearchAll],
    ),
    ("--offset", &[Kind::Search, Kind::SearchAll]),
    ("--sort", &[Kind::Search, Kind::SearchAll]),
    ("--mode", &[Kind::Search, Kind::SearchAll]),
    ("--max-chars", &[Kind::Message, Kind::AttachmentText]),
    ("--group-by", &[Kind::Stats]),
    ("--query", &[Kind::Export]),
    ("--ids", &[Kind::Export]),
    ("--folder", &[Kind::Export]),
    ("--format", &[Kind::Export]),
    ("--out", &[Kind::Export]),
    ("--file-name", &[Kind::Export]),
    ("--data-dir", &[]),
];

/// Options without a value, with the commands they apply to (empty: every data command).
const FLAG_OPTIONS: [(&str, &[Kind]); 2] = [("--json", &[]), ("--overwrite", &[Kind::Export])];

/// `--a`, `--a and --b`, `--a, --b and --c` for the commands `kinds`.
fn command_list(kinds: &[Kind]) -> String {
    let names: Vec<&str> = kinds.iter().map(|k| command_name(*k)).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

fn command_kind(arg: &str) -> Option<Kind> {
    COMMANDS
        .iter()
        .find(|(name, _)| *name == arg)
        .map(|(_, kind)| *kind)
}

fn command_name(kind: Kind) -> &'static str {
    COMMANDS
        .iter()
        .find(|(_, k)| *k == kind)
        .map_or("", |(name, _)| *name)
}

/// Process arguments sorted for the early dispatch of `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessArgs {
    /// `argv[1]` is missing, is not Unicode or does not start with `--`: start the app, which
    /// reads its file paths with `std::env::args_os`.
    App,
    /// `argv[1]` is a `--` flag and every argument is Unicode.
    Command(Vec<String>),
    /// `argv[1]` is the `--` flag `flag`, but a later argument is not Unicode.
    NotUnicode { flag: String },
}

/// Sorts the process arguments from `argv[1]` only. File names are arbitrary bytes on Linux
/// (a file association passes them through `%F`), so a non-Unicode argument never panics: it
/// starts the app, or is an error of the command flag that precedes it.
pub fn process_args(args: Vec<std::ffi::OsString>) -> ProcessArgs {
    let flag = match args.get(1).map(|first| first.to_str()) {
        Some(Some(first)) if first.starts_with("--") => first.to_string(),
        _ => return ProcessArgs::App,
    };
    let converted: Option<Vec<String>> = args.into_iter().map(|a| a.into_string().ok()).collect();
    match converted {
        Some(args) => ProcessArgs::Command(args),
        None => ProcessArgs::NotUnicode { flag },
    }
}

/// Message of [`ProcessArgs::NotUnicode`].
pub const NOT_UNICODE: &str =
    "every argument must be valid Unicode text: rename the file or pass another path";

/// Parses the process arguments: `None` when `argv[1]` does not start with `--` (normal app
/// start, file paths) or is a flag handled elsewhere (`--mcp`, `--export-mcpb`); otherwise the
/// invocation, or a usage error. An unknown flag in `argv[1]` is a usage error, so that a typo
/// never opens a window.
pub fn parse_args(args: &[String]) -> Option<Result<Invocation, UsageError>> {
    let first = args.get(1)?;
    if !first.starts_with("--") || RESERVED.contains(&first.as_str()) {
        return None;
    }
    Some(parse_invocation(first, args.get(2..).unwrap_or_default()))
}

/// Shown in a usage error for an argument (bounded; control characters, bidi overrides and
/// isolates and other invisible format characters replaced, as in the other echoes).
fn shown(arg: &str) -> String {
    let mut out: String = arg
        .chars()
        .take(60)
        .map(|c| {
            if c.is_control() || crate::mcp::sanitize::is_smuggling_char(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if arg.chars().count() > 60 {
        out.push('…');
    }
    out
}

fn parse_invocation(first: &str, rest: &[String]) -> Result<Invocation, UsageError> {
    let kind = command_kind(first).ok_or_else(|| {
        if VALUE_OPTIONS
            .iter()
            .any(|(name, _)| first.split('=').next() == Some(*name))
            || FLAG_OPTIONS.iter().any(|(name, _)| first == *name)
        {
            usage(format!(
                "the command must come first, before {} (for example: mbox-viewer \
                 --list-mailboxes --json)",
                shown(first)
            ))
        } else {
            usage(format!("unknown command {}", shown(first)))
        }
    })?;
    let mut positionals: Vec<String> = Vec::new();
    let mut flags: Vec<&'static str> = Vec::new();
    let mut values: Vec<(&'static str, String)> = Vec::new();
    let mut iter = rest.iter();
    let mut options_ended = false;
    while let Some(arg) = iter.next() {
        if options_ended || !arg.starts_with("--") {
            positionals.push(arg.clone());
            continue;
        }
        if arg == "--" {
            options_ended = true;
            continue;
        }
        if let Some((flag, applies_to)) = FLAG_OPTIONS.iter().find(|(name, _)| name == arg) {
            if flags.contains(flag) {
                return Err(usage(format!("{flag} is given twice")));
            }
            if !applies_to.is_empty() && !applies_to.contains(&kind) {
                return Err(usage(format!(
                    "{flag} only applies to {}",
                    command_list(applies_to)
                )));
            }
            flags.push(flag);
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let option = VALUE_OPTIONS
            .iter()
            .find(|(n, _)| *n == name)
            .filter(|(n, _)| *n != "--data-dir" || cfg!(debug_assertions));
        let Some((option, applies_to)) = option else {
            if command_kind(name).is_some() {
                return Err(usage(format!(
                    "{} and {} cannot be combined: run one command at a time",
                    command_name(kind),
                    shown(name)
                )));
            }
            return Err(usage(format!("unknown option {}", shown(name))));
        };
        let value = match inline {
            Some(value) => value,
            None => iter
                .next()
                .cloned()
                .ok_or_else(|| usage(format!("{option} needs a value")))?,
        };
        if values.iter().any(|(n, _)| n == option) {
            return Err(usage(format!("{option} is given twice")));
        }
        if !applies_to.is_empty() && !applies_to.contains(&kind) {
            return Err(usage(format!(
                "{option} only applies to {}",
                command_list(applies_to)
            )));
        }
        values.push((option, value));
    }
    let json = flags.contains(&"--json");
    if matches!(kind, Kind::Help | Kind::Version) {
        if !flags.is_empty() || !values.is_empty() || !positionals.is_empty() {
            return Err(usage(format!("{} takes no argument", command_name(kind))));
        }
        let command = if kind == Kind::Help {
            Command::Help
        } else {
            Command::Version
        };
        return Ok(Invocation {
            command,
            json: false,
            data_dir: None,
        });
    }
    let data_dir = take(&values, "--data-dir").map(PathBuf::from);
    let command = build_command(kind, &positionals, &values, &flags)?;
    Ok(Invocation {
        command,
        json,
        data_dir,
    })
}

/// Value of an option given on the command line.
fn take<'v>(values: &'v [(&'static str, String)], name: &str) -> Option<&'v str> {
    values
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.as_str())
}

fn build_command(
    kind: Kind,
    positionals: &[String],
    values: &[(&'static str, String)],
    flags: &[&'static str],
) -> Result<Command, UsageError> {
    let take = |name: &str| take(values, name);
    let name = command_name(kind);
    let mailbox = || -> Result<String, UsageError> {
        match positionals.first() {
            Some(m) if !m.trim().is_empty() => Ok(m.clone()),
            Some(_) => Err(usage(format!("{name}: the mailbox argument is empty"))),
            None => Err(usage(format!(
                "{name} needs a mailbox: an id from --list-mailboxes or the start of its name"
            ))),
        }
    };
    let exactly = |n: usize, what: &str| -> Result<(), UsageError> {
        if positionals.len() > n {
            let extra = positionals.get(n).map(String::as_str).unwrap_or_default();
            return Err(usage(format!(
                "{name} takes {what}, so {} is not expected",
                shown(extra)
            )));
        }
        Ok(())
    };
    let query_from = |first: usize| -> Result<String, UsageError> {
        let query = positionals.get(first..).unwrap_or_default().join(" ");
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(usage(format!(
                "{name}: the query must have at most {MAX_QUERY_CHARS} characters"
            )));
        }
        Ok(query)
    };
    let limit = |min: usize, max: usize, default: usize| -> Result<usize, UsageError> {
        Ok(number(take("--limit"), "--limit", min as u64, max as u64)?
            .map_or(default, |n| usize::try_from(n).unwrap_or(default)))
    };
    let offset = || -> Result<usize, UsageError> {
        let max_offset = u64::try_from(SEARCH_MAX_OFFSET).unwrap_or(10_000);
        Ok(number(take("--offset"), "--offset", 0, max_offset)?
            .map_or(0, |n| usize::try_from(n).unwrap_or(0)))
    };
    Ok(match kind {
        Kind::Stats => {
            let mailbox = mailbox()?;
            let query = query_from(1)?;
            let group_by = match take("--group-by") {
                Some(value) => group_by_of(value).ok_or_else(|| {
                    usage(format!(
                        "--group-by accepts sender, domain, month, label or weekday (got {})",
                        shown(value)
                    ))
                })?,
                None => {
                    return Err(usage(
                        "--stats needs --group-by sender, domain, month, label or weekday",
                    ));
                }
            };
            let limit = limit(1, MAX_STATS_LIMIT, DEFAULT_STATS_LIMIT)?;
            Command::Stats {
                mailbox,
                query,
                group_by,
                limit,
            }
        }
        Kind::Similar => {
            let mailbox = mailbox()?;
            let id = message_id(positionals.get(1), name)?;
            exactly(2, "a mailbox and a message id")?;
            let default = usize::try_from(SIMILAR_DEFAULT_LIMIT).unwrap_or(10);
            Command::Similar {
                mailbox,
                id,
                limit: limit(1, MAX_SIMILAR_LIMIT, default)?,
            }
        }
        Kind::AttachmentText => {
            let mailbox = mailbox()?;
            let id = message_id(positionals.get(1), name)?;
            let index = match positionals.get(2) {
                Some(value) if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                    value.parse::<usize>().map_err(|_| {
                        usage(format!(
                            "the attachment index is too large (got {})",
                            shown(value)
                        ))
                    })?
                }
                Some(value) => {
                    return Err(usage(format!(
                        "the attachment index must be a whole number listed by --message (got {})",
                        shown(value)
                    )));
                }
                None => {
                    return Err(usage(format!(
                        "{name} needs an attachment index after the message id (the indexes are \
                         listed by --message)"
                    )));
                }
            };
            exactly(3, "a mailbox, a message id and an attachment index")?;
            let max_chars = number(
                take("--max-chars"),
                "--max-chars",
                ATTACHMENT_MIN_CHARS,
                ATTACHMENT_MAX_CHARS,
            )?
            .unwrap_or(ATTACHMENT_DEFAULT_CHARS);
            Command::AttachmentText {
                mailbox,
                id,
                index,
                max_chars,
            }
        }
        Kind::Export => {
            let mailbox = mailbox()?;
            exactly(
                1,
                "a mailbox only (pass the messages with --query, --ids or --folder)",
            )?;
            let selection = match (take("--query"), take("--ids"), take("--folder")) {
                (Some(query), None, None) => {
                    if query.chars().count() > MAX_QUERY_CHARS {
                        return Err(usage(format!(
                            "--query must have at most {MAX_QUERY_CHARS} characters"
                        )));
                    }
                    Selection::Query(query.to_string())
                }
                (None, Some(ids), None) => Selection::Ids(id_list(ids)?),
                (None, None, Some(folder)) => {
                    if folder.trim().is_empty() {
                        return Err(usage("--folder needs a folder id or name"));
                    }
                    Selection::Folder(folder.to_string())
                }
                (None, None, None) => {
                    return Err(usage(
                        "--export needs --query \"<query>\" (an empty query selects every message), \
                         --ids <id,id,...> or --folder <folder id or name>",
                    ));
                }
                _ => {
                    return Err(usage(
                        "--export takes only one of --query, --ids and --folder",
                    ));
                }
            };
            let format = match take("--format") {
                None => ExportFormat::Mbox,
                Some(value) => format_of(value).ok_or_else(|| {
                    usage(format!(
                        "--format accepts mbox or eml_zip (got {})",
                        shown(value)
                    ))
                })?,
            };
            let out = match take("--out") {
                Some(dir) if !dir.is_empty() => PathBuf::from(dir),
                _ => {
                    return Err(usage(
                        "--export needs --out <folder>, the folder to write the file into",
                    ));
                }
            };
            let file_name = take("--file-name").map(str::to_string);
            let overwrite = flags.contains(&"--overwrite");
            Command::Export {
                mailbox,
                selection,
                format,
                out,
                file_name,
                overwrite,
            }
        }
        Kind::SearchAll => {
            let query = query_from(0)?;
            let limit = limit(SEARCH_MIN_LIMIT, SEARCH_MAX_LIMIT, SEARCH_DEFAULT_LIMIT)?;
            let offset = offset()?;
            Command::SearchAll {
                query,
                limit,
                offset,
                sort: sort_option(take("--sort"))?,
                mode: mode_option(take("--mode"))?,
            }
        }
        Kind::ListMailboxes => {
            exactly(0, "no argument")?;
            Command::ListMailboxes
        }
        Kind::Search => {
            let mailbox = mailbox()?;
            let query = query_from(1)?;
            let limit = limit(SEARCH_MIN_LIMIT, SEARCH_MAX_LIMIT, SEARCH_DEFAULT_LIMIT)?;
            let offset = offset()?;
            Command::Search {
                mailbox,
                query,
                limit,
                offset,
                sort: sort_option(take("--sort"))?,
                mode: mode_option(take("--mode"))?,
            }
        }
        Kind::Message | Kind::Thread => {
            let mailbox = mailbox()?;
            let id = message_id(positionals.get(1), name)?;
            exactly(2, "a mailbox and a message id")?;
            if kind == Kind::Thread {
                Command::Thread { mailbox, id }
            } else {
                let max_chars = number(
                    take("--max-chars"),
                    "--max-chars",
                    MESSAGE_MIN_CHARS,
                    MESSAGE_MAX_CHARS,
                )?
                .unwrap_or(MESSAGE_MAX_CHARS);
                Command::Message {
                    mailbox,
                    id,
                    max_chars,
                }
            }
        }
        Kind::Labels | Kind::TagsAndFolders => {
            let mailbox = mailbox()?;
            exactly(1, "a mailbox only")?;
            if kind == Kind::Labels {
                Command::Labels { mailbox }
            } else {
                Command::TagsAndFolders { mailbox }
            }
        }
        Kind::Help => Command::Help,
        Kind::Version => Command::Version,
    })
}

/// `--sort` value.
fn sort_option(value: Option<&str>) -> Result<SortOrder, UsageError> {
    match value {
        None | Some("date_desc") => Ok(SortOrder::DateDesc),
        Some("date_asc") => Ok(SortOrder::DateAsc),
        Some("relevance") => Ok(SortOrder::Relevance),
        Some(other) => Err(usage(format!(
            "--sort accepts date_desc, date_asc or relevance (got {})",
            shown(other)
        ))),
    }
}

/// `--mode` value.
fn mode_option(value: Option<&str>) -> Result<SearchMode, UsageError> {
    match value {
        None => Ok(SearchMode::Keyword),
        Some(v) => SearchMode::parse(v).ok_or_else(|| {
            usage(format!(
                "--mode accepts keyword, semantic or hybrid (got {})",
                shown(v)
            ))
        }),
    }
}

/// `--ids 3,7,12`: 1 to [`MAX_EXPORT_MESSAGES`] distinct message ids separated by commas.
fn id_list(value: &str) -> Result<Vec<u64>, UsageError> {
    let mut ids: Vec<u64> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for part in value.split(',').map(str::trim) {
        let id = match part.parse::<u64>() {
            Ok(id) if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) => id,
            _ => {
                return Err(usage(format!(
                    "--ids takes message ids separated by commas, such as 3,7,12 (got {})",
                    shown(part)
                )));
            }
        };
        if seen.insert(id) {
            ids.push(id);
        }
    }
    if ids.len() > MAX_EXPORT_MESSAGES {
        return Err(usage(format!(
            "--ids takes at most {MAX_EXPORT_MESSAGES} message ids"
        )));
    }
    Ok(ids)
}

/// Optional integer option within `min..=max` (decimal digits only).
fn number(
    value: Option<&str>,
    option: &str,
    min: u64,
    max: u64,
) -> Result<Option<u64>, UsageError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    match value.parse::<u64>() {
        Ok(n) if digits && (min..=max).contains(&n) => Ok(Some(n)),
        _ => Err(usage(format!(
            "{option} must be a whole number from {min} to {max} (got {})",
            shown(value)
        ))),
    }
}

fn message_id(value: Option<&String>, name: &str) -> Result<u64, UsageError> {
    let Some(value) = value else {
        return Err(usage(format!(
            "{name} needs a message id after the mailbox (the ids are listed by --search)"
        )));
    };
    match value.parse::<u64>() {
        Ok(id) if value.bytes().all(|b| b.is_ascii_digit()) => Ok(id),
        _ => Err(usage(format!(
            "the message id must be a whole number listed by --search (got {})",
            shown(value)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(rest: &[&str]) -> Option<Result<Invocation, UsageError>> {
        let argv: Vec<String> = std::iter::once("mbox-viewer")
            .chain(rest.iter().copied())
            .map(str::to_string)
            .collect();
        parse_args(&argv)
    }

    fn ok(rest: &[&str]) -> Invocation {
        match parse(rest) {
            Some(Ok(invocation)) => invocation,
            other => panic!("{rest:?}: {other:?}"),
        }
    }

    fn err(rest: &[&str]) -> String {
        match parse(rest) {
            Some(Err(UsageError(message))) => message,
            other => panic!("{rest:?}: usage error expected, got {other:?}"),
        }
    }

    fn command(rest: &[&str]) -> Command {
        ok(rest).command
    }

    #[test]
    fn app_starts_without_a_leading_double_dash_flag() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["/tmp/a.mbox"]), None);
        assert_eq!(parse(&["/tmp/a.mbox", "--search", "x"]), None);
        assert_eq!(parse(&["-psn_0_12345"]), None);
        assert_eq!(parse(&["--mcp"]), None);
        assert_eq!(parse(&["--export-mcpb", "x.mcpb"]), None);
    }

    #[test]
    fn help_version_and_list() {
        assert_eq!(command(&["--help"]), Command::Help);
        assert_eq!(command(&["--version"]), Command::Version);
        assert_eq!(command(&["--list-mailboxes"]), Command::ListMailboxes);
        assert!(!ok(&["--list-mailboxes"]).json);
        assert!(ok(&["--list-mailboxes", "--json"]).json);
        assert!(err(&["--help", "--json"]).contains("takes no argument"));
        assert!(err(&["--version", "x"]).contains("takes no argument"));
        assert!(err(&["--list-mailboxes", "extra"]).contains("extra is not expected"));
    }

    #[test]
    fn search_defaults_and_options() {
        assert_eq!(
            command(&["--search", "inbox", "from:alice"]),
            Command::Search {
                mailbox: "inbox".into(),
                query: "from:alice".into(),
                limit: SEARCH_DEFAULT_LIMIT,
                offset: 0,
                sort: SortOrder::DateDesc,
                mode: SearchMode::Keyword,
            }
        );
        assert_eq!(
            command(&[
                "--search",
                "inbox",
                "--limit",
                "1000",
                "--offset=20",
                "--sort",
                "relevance",
                "a",
                "b"
            ]),
            Command::Search {
                mailbox: "inbox".into(),
                query: "a b".into(),
                limit: 1000,
                offset: 20,
                sort: SortOrder::Relevance,
                mode: SearchMode::Keyword,
            }
        );
        // No query: every message. A query starting with a single dash is a negation.
        let Command::Search { query, .. } = command(&["--search", "inbox"]) else {
            panic!()
        };
        assert_eq!(query, "");
        let Command::Search { query, .. } = command(&["--search", "inbox", "-is:read"]) else {
            panic!()
        };
        assert_eq!(query, "-is:read");
        // `--` ends the options.
        let Command::Search { query, .. } = command(&["--search", "inbox", "--", "--json"]) else {
            panic!()
        };
        assert_eq!(query, "--json");
        let Command::Search { sort, .. } = command(&["--search", "inbox", "--sort=date_asc"])
        else {
            panic!()
        };
        assert_eq!(sort, SortOrder::DateAsc);
        for (value, mode) in [
            ("keyword", SearchMode::Keyword),
            ("semantic", SearchMode::Semantic),
            ("hybrid", SearchMode::Hybrid),
        ] {
            let Command::Search { mode: got, .. } =
                command(&["--search", "inbox", "--mode", value, "facture"])
            else {
                panic!()
            };
            assert_eq!(got, mode);
        }
        let Command::SearchAll { mode, .. } = command(&["--search-all", "--mode=hybrid", "x"])
        else {
            panic!()
        };
        assert_eq!(mode, SearchMode::Hybrid);
        assert!(err(&["--search", "inbox", "--mode", "fuzzy"]).contains("--mode accepts"));
        assert!(!err(&["--message", "inbox", "1", "--mode", "hybrid"]).is_empty());
    }

    #[test]
    fn numeric_options_are_bounded() {
        for bad in ["0", "1001", "-1", "1.5", "ten", "", "+5"] {
            assert!(
                err(&["--search", "inbox", "--limit", bad]).contains("--limit must be"),
                "{bad}"
            );
        }
        assert!(err(&["--search", "inbox", "--offset", "10001"]).contains("from 0 to 10000"));
        assert!(
            err(&["--message", "inbox", "1", "--max-chars", "999"]).contains("from 1000 to 20000")
        );
        assert!(
            err(&["--message", "inbox", "1", "--max-chars", "20001"])
                .contains("from 1000 to 20000")
        );
        let Command::Message { max_chars, .. } = command(&["--message", "inbox", "1"]) else {
            panic!()
        };
        assert_eq!(max_chars, MESSAGE_MAX_CHARS);
        let Command::Message { max_chars, .. } =
            command(&["--message", "inbox", "1", "--max-chars=1000"])
        else {
            panic!()
        };
        assert_eq!(max_chars, 1000);
        assert!(err(&["--search", "inbox", "--sort", "size"]).contains("--sort accepts"));
    }

    #[test]
    fn message_and_thread_need_a_mailbox_and_an_id() {
        assert_eq!(
            command(&["--message", "inbox", "42", "--json"]),
            Command::Message {
                mailbox: "inbox".into(),
                id: 42,
                max_chars: MESSAGE_MAX_CHARS
            }
        );
        assert_eq!(
            command(&["--thread", "inbox", "7"]),
            Command::Thread {
                mailbox: "inbox".into(),
                id: 7
            }
        );
        assert!(err(&["--message"]).contains("needs a mailbox"));
        assert!(err(&["--message", "inbox"]).contains("needs a message id"));
        assert!(err(&["--thread", "inbox", "x"]).contains("whole number"));
        assert!(err(&["--thread", "inbox", "-1"]).contains("whole number"));
        assert!(err(&["--message", "inbox", "1", "2"]).contains("2 is not expected"));
        assert!(err(&["--message", "", "1"]).contains("empty"));
    }

    #[test]
    fn labels_and_tags_take_a_mailbox_only() {
        assert_eq!(
            command(&["--labels", "inbox"]),
            Command::Labels {
                mailbox: "inbox".into()
            }
        );
        assert_eq!(
            command(&["--tags-and-folders", "inbox", "--json"]),
            Command::TagsAndFolders {
                mailbox: "inbox".into()
            }
        );
        assert!(err(&["--labels"]).contains("needs a mailbox"));
        assert!(err(&["--labels", "a", "b"]).contains("b is not expected"));
    }

    #[test]
    fn unknown_misplaced_duplicate_and_combined_flags_are_usage_errors() {
        assert!(err(&["--bogus"]).contains("unknown command --bogus"));
        assert!(err(&["--json", "--list-mailboxes"]).contains("must come first"));
        assert!(err(&["--limit=5", "--search", "x"]).contains("must come first"));
        assert!(err(&["--list-mailboxes", "--verbose"]).contains("unknown option --verbose"));
        assert!(err(&["--list-mailboxes", "--json", "--json"]).contains("twice"));
        assert!(err(&["--search", "x", "--limit", "5", "--limit", "6"]).contains("twice"));
        assert!(err(&["--search", "x", "--limit"]).contains("needs a value"));
        assert!(err(&["--list-mailboxes", "--search", "x"]).contains("cannot be combined"));
        assert!(err(&["--labels", "x", "--limit", "5"]).contains("only applies to --search"));
        assert!(
            err(&["--search", "x", "--max-chars", "1000"]).contains("only applies to --message")
        );
        assert!(
            err(&["--search", "x", "--overwrite"]).contains("--overwrite only applies to --export")
        );
        // Arguments are shown bounded and without control characters.
        let message = err(&[&format!("--{}\u{1b}[31m", "x".repeat(100))]);
        assert!(!message.contains('\u{1b}'));
        assert!(message.chars().count() < 100);
        // Bidi overrides, isolates and zero-width characters are replaced too.
        let message = err(&["--bogus\u{202E}gpj.exe\u{2066}\u{200B}x"]);
        for c in ['\u{202E}', '\u{2066}', '\u{200B}'] {
            assert!(!message.contains(c), "{c:?} in {message}");
        }
        assert!(message.contains("--bogus?gpj.exe??x"), "{message}");
    }

    #[test]
    fn stats_similar_and_attachment_text() {
        assert_eq!(
            command(&[
                "--stats",
                "inbox",
                "from:alice",
                "after:2024/01/01",
                "--group-by",
                "month"
            ]),
            Command::Stats {
                mailbox: "inbox".into(),
                query: "from:alice after:2024/01/01".into(),
                group_by: GroupBy::Month,
                limit: DEFAULT_STATS_LIMIT,
            }
        );
        let Command::Stats { limit, query, .. } =
            command(&["--stats", "inbox", "--group-by=sender", "--limit", "100"])
        else {
            panic!()
        };
        assert_eq!((limit, query.as_str()), (100, ""));
        assert!(err(&["--stats", "inbox"]).contains("needs --group-by"));
        assert!(err(&["--stats", "inbox", "--group-by", "subject"]).contains("--group-by accepts"));
        assert!(
            err(&["--stats", "inbox", "--group-by", "label", "--limit", "101"])
                .contains("from 1 to 100")
        );
        assert_eq!(
            command(&["--similar", "inbox", "4"]),
            Command::Similar {
                mailbox: "inbox".into(),
                id: 4,
                limit: 10
            }
        );
        assert!(err(&["--similar", "inbox", "4", "--limit", "51"]).contains("from 1 to 50"));
        assert!(err(&["--similar", "inbox"]).contains("needs a message id"));
        assert_eq!(
            command(&[
                "--attachment-text",
                "inbox",
                "4",
                "1",
                "--max-chars",
                "200000"
            ]),
            Command::AttachmentText {
                mailbox: "inbox".into(),
                id: 4,
                index: 1,
                max_chars: 200_000
            }
        );
        let Command::AttachmentText { max_chars, .. } =
            command(&["--attachment-text", "inbox", "4", "0"])
        else {
            panic!()
        };
        assert_eq!(max_chars, ATTACHMENT_DEFAULT_CHARS);
        assert!(err(&["--attachment-text", "inbox", "4"]).contains("needs an attachment index"));
        assert!(
            err(&["--attachment-text", "inbox", "4", "x"]).contains("attachment index must be")
        );
        assert!(err(&["--attachment-text", "inbox", "4", "0", "9"]).contains("9 is not expected"));
        assert!(
            err(&[
                "--attachment-text",
                "inbox",
                "4",
                "0",
                "--max-chars",
                "200001"
            ])
            .contains("from 1000 to 200000")
        );
    }

    #[test]
    fn export_and_search_all() {
        assert_eq!(
            command(&[
                "--export",
                "inbox",
                "--ids",
                "3, 7,3",
                "--out",
                "/tmp/x",
                "--format",
                "eml_zip",
                "--overwrite"
            ]),
            Command::Export {
                mailbox: "inbox".into(),
                selection: Selection::Ids(vec![3, 7]),
                format: ExportFormat::EmlZip,
                out: PathBuf::from("/tmp/x"),
                file_name: None,
                overwrite: true,
            }
        );
        assert_eq!(
            command(&[
                "--export",
                "inbox",
                "--query=",
                "--out=/tmp/x",
                "--file-name",
                "all"
            ]),
            Command::Export {
                mailbox: "inbox".into(),
                selection: Selection::Query(String::new()),
                format: ExportFormat::Mbox,
                out: PathBuf::from("/tmp/x"),
                file_name: Some("all".into()),
                overwrite: false,
            }
        );
        assert!(err(&["--export", "inbox", "--out", "/tmp/x"]).contains("needs --query"));
        assert!(
            err(&[
                "--export", "inbox", "--query", "a", "--ids", "1", "--out", "/tmp/x"
            ])
            .contains("only one of --query, --ids and --folder")
        );
        assert!(
            err(&[
                "--export", "inbox", "--folder", "Later", "--ids", "1", "--out", "/tmp/x"
            ])
            .contains("only one of")
        );
        assert!(err(&["--export", "inbox", "--folder=", "--out", "/tmp/x"]).contains("--folder"));
        assert_eq!(
            command(&["--export", "inbox", "--folder", "Kept news", "--out=/tmp/x"]),
            Command::Export {
                mailbox: "inbox".into(),
                selection: Selection::Folder("Kept news".into()),
                format: ExportFormat::Mbox,
                out: PathBuf::from("/tmp/x"),
                file_name: None,
                overwrite: false,
            }
        );
        assert!(
            err(&["--search", "inbox", "--folder", "x"])
                .contains("--folder only applies to --export")
        );
        assert!(err(&["--export", "inbox", "--ids", "1"]).contains("needs --out"));
        assert!(
            err(&["--export", "inbox", "--ids", "1,,2", "--out", "/tmp/x"])
                .contains("separated by commas")
        );
        assert!(
            err(&[
                "--export", "inbox", "--ids", "1", "--out", "/tmp/x", "--format", "pdf"
            ])
            .contains("mbox or eml_zip")
        );
        assert!(
            err(&[
                "--export", "inbox", "extra", "--ids", "1", "--out", "/tmp/x"
            ])
            .contains("extra is not expected")
        );
        assert!(
            err(&[
                "--export",
                "inbox",
                "--ids",
                "1",
                "--out",
                "/tmp/x",
                "--overwrite",
                "--overwrite"
            ])
            .contains("twice")
        );
        assert_eq!(
            command(&[
                "--search-all",
                "kayak",
                "trip",
                "--sort",
                "relevance",
                "--limit",
                "5"
            ]),
            Command::SearchAll {
                query: "kayak trip".into(),
                limit: 5,
                offset: 0,
                sort: SortOrder::Relevance,
                mode: SearchMode::Keyword,
            }
        );
        let Command::SearchAll { query, limit, .. } = command(&["--search-all"]) else {
            panic!()
        };
        assert_eq!((query.as_str(), limit), ("", SEARCH_DEFAULT_LIMIT));
        assert!(
            err(&["--search-all", "x", "--group-by", "sender"]).contains("only applies to --stats")
        );
    }

    #[test]
    fn the_query_shares_the_bound_of_the_mcp_tool() {
        let long = "a".repeat(MAX_QUERY_CHARS + 1);
        assert!(err(&["--search", "inbox", &long]).contains("at most 2000 characters"));
        let words = ["x"; 1001];
        let mut argv = vec!["--search", "inbox"];
        argv.extend(words);
        assert!(
            err(&argv).contains("at most 2000 characters"),
            "joined with spaces: 2001"
        );
        let fits = "é".repeat(MAX_QUERY_CHARS);
        let Command::Search { query, .. } = command(&["--search", "inbox", &fits]) else {
            panic!()
        };
        assert_eq!(query.chars().count(), MAX_QUERY_CHARS);
    }

    fn os(args: &[&str]) -> Vec<std::ffi::OsString> {
        std::iter::once("mbox-viewer")
            .chain(args.iter().copied())
            .map(Into::into)
            .collect()
    }

    #[test]
    fn process_arguments_dispatch_from_the_first_argument_only() {
        assert_eq!(process_args(os(&[])), ProcessArgs::App);
        assert_eq!(
            process_args(os(&["/tmp/a.mbox", "--search"])),
            ProcessArgs::App
        );
        assert_eq!(process_args(os(&["-psn_0_1"])), ProcessArgs::App);
        assert_eq!(
            process_args(os(&["--search", "inbox", "x"])),
            ProcessArgs::Command(
                ["mbox-viewer", "--search", "inbox", "x"]
                    .map(String::from)
                    .to_vec()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_arguments_never_panic() {
        use std::os::unix::ffi::OsStringExt;
        let latin1 = || std::ffi::OsString::from_vec(b"caf\xe9.mbox".to_vec());
        // A file name in a legacy encoding (Linux file association, %F) starts the app.
        let mut argv = os(&[]);
        argv.push(latin1());
        assert_eq!(process_args(argv), ProcessArgs::App);
        let mut argv = os(&["/tmp/a.mbox"]);
        argv.push(latin1());
        assert_eq!(process_args(argv), ProcessArgs::App);
        // After a command flag, it is an error of that command, not a panic.
        let mut argv = os(&["--search", "inbox"]);
        argv.push(latin1());
        assert_eq!(
            process_args(argv),
            ProcessArgs::NotUnicode {
                flag: "--search".into()
            }
        );
        let mut argv = os(&["--export-mcpb"]);
        argv.push(latin1());
        assert_eq!(
            process_args(argv),
            ProcessArgs::NotUnicode {
                flag: "--export-mcpb".into()
            }
        );
    }

    #[test]
    fn data_dir_override_exists_in_debug_builds_only() {
        let parsed = parse(&["--list-mailboxes", "--data-dir", "/tmp/d"]);
        if cfg!(debug_assertions) {
            assert_eq!(
                parsed,
                Some(Ok(Invocation {
                    command: Command::ListMailboxes,
                    json: false,
                    data_dir: Some("/tmp/d".into()),
                }))
            );
        } else {
            assert!(matches!(parsed, Some(Err(_))));
        }
    }
}
