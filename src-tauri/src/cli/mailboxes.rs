//! Mailbox commands of the exclusive class (spec
//! `docs/superpowers/specs/2026-12-06-cli-complete-design.md`, sections 4.3, 6.6, 6.7, 7 and 8):
//! `--index`, `--update`, `--reindex`, `--remove` and `--embed`.
//!
//! Every command resolves its mailbox arguments against the registry first (an unknown name
//! exits 1 and starts nothing), then opens an exclusive [`Session`] (exit 5 while the app or
//! another command holds the data folder), starts the work of each target, waits until every job
//! is over and compares `state().list()` before and after to tell the action of each target:
//! `indexed`, `reindexed`, `unchanged`, `prepared`, `removed`, `failed`, `missing` or
//! `cancelled`. The mailbox objects of the result are the `list_mailboxes` items, rebuilt from
//! the registry once the session is finished. A target that failed, went missing or was
//! cancelled makes the command exit 6, with the result still printed and one stderr line per
//! failed target.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{Map, Value, json};

use super::args::MailboxesCmd;
use super::session::{Session, Waited};
use super::{CliError, Invocation, Reply, clean, load, render, resolve_mailbox};
use crate::error::AppError;
use crate::index::indexer::META_FILE;
use crate::mcp::catalog::Registry;
use crate::mcp::tools::{self, Ctx};
use crate::messages::ErrorCode;
use crate::model::{SemanticInfo, SemanticState};
use crate::state::{AppState, Emitter, MailboxInfo, MailboxStatus, SourceCheck, StatusReason};

pub fn run(invocation: &Invocation, command: &MailboxesCmd) -> Result<Reply, CliError> {
    match command {
        MailboxesCmd::Index {
            paths,
            entry,
            embed,
        } => index(invocation, command.flag(), paths, entry.as_deref(), *embed),
        MailboxesCmd::Update { mailboxes, embed } => {
            update(invocation, command.flag(), mailboxes, *embed, Job::Check)
        }
        MailboxesCmd::Reindex { mailboxes, embed } => {
            update(invocation, command.flag(), mailboxes, *embed, Job::Reindex)
        }
        MailboxesCmd::Remove { mailboxes, yes } => {
            remove(invocation, command.flag(), mailboxes, *yes)
        }
        MailboxesCmd::Embed { mailboxes } => embed(invocation, command.flag(), mailboxes),
    }
}

/// What happened to one mailbox (`results[].action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Indexed,
    Reindexed,
    Prepared,
    Removed,
    Unchanged,
    Failed,
    Missing,
    Cancelled,
}

impl Action {
    /// Summary order.
    const ALL: [Action; 8] = [
        Action::Indexed,
        Action::Reindexed,
        Action::Prepared,
        Action::Removed,
        Action::Unchanged,
        Action::Failed,
        Action::Missing,
        Action::Cancelled,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Action::Indexed => "indexed",
            Action::Reindexed => "reindexed",
            Action::Prepared => "prepared",
            Action::Removed => "removed",
            Action::Unchanged => "unchanged",
            Action::Failed => "failed",
            Action::Missing => "missing",
            Action::Cancelled => "cancelled",
        }
    }

    /// The target counts as failed (exit 6).
    fn is_failure(self) -> bool {
        matches!(self, Action::Failed | Action::Missing | Action::Cancelled)
    }
}

/// `results[].error`: `{ code, message, params }`.
#[derive(Debug, Clone, PartialEq)]
struct Problem {
    code: String,
    message: String,
    params: Value,
}

impl Problem {
    /// An engine error: its code of `docs/messages.md`, or its kind for an uncoded error.
    fn of_error(error: &AppError) -> Problem {
        let params = match error {
            AppError::Coded { params, .. } => {
                serde_json::to_value(params).unwrap_or_else(|_| json!({}))
            }
            _ => json!({}),
        };
        Problem {
            code: error
                .code()
                .map_or_else(|| error.kind().to_string(), |c| c.as_str().to_string()),
            message: error.to_string(),
            params,
        }
    }

    /// A job that ended badly: the stable reason of the status, else the action itself.
    fn of_status(action: Action, reason: Option<StatusReason>, message: Option<&str>) -> Problem {
        let code = reason
            .and_then(|r| serde_json::to_value(r).ok())
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| action.as_str().to_string());
        let message = message
            .map(str::to_string)
            .or_else(|| reason.map(|r| r.message().to_string()))
            .unwrap_or_else(|| format!("the job ended with the action {}", action.as_str()));
        Problem {
            code,
            message,
            params: json!({}),
        }
    }
}

/// The work started for one input (a path or a mailbox argument): the mailboxes it concerns and
/// the error of the call that started it, if any.
#[derive(Debug, Default)]
struct Target {
    input: String,
    ids: Vec<String>,
    error: Option<AppError>,
    /// A job (indexing, preparation) was started for its mailboxes.
    started: bool,
}

impl Target {
    fn new(input: impl Into<String>) -> Target {
        Target {
            input: input.into(),
            ..Target::default()
        }
    }

    fn failed(input: impl Into<String>, error: AppError) -> Target {
        Target {
            input: input.into(),
            error: Some(error),
            ..Target::default()
        }
    }
}

/// A mailbox as seen at one moment: its info and the signature of its index metadata file,
/// which every rebuild rewrites (`indexed_at` counts in seconds and can stay the same).
#[derive(Debug, Clone)]
struct Seen {
    info: MailboxInfo,
    meta: Option<(u64, SystemTime)>,
}

fn seen_all(state: &AppState) -> HashMap<String, Seen> {
    state
        .list()
        .into_iter()
        .map(|info| {
            let meta = meta_signature(state, &info.id);
            (info.id.clone(), Seen { info, meta })
        })
        .collect()
}

fn meta_signature(state: &AppState, id: &str) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(state.index_dir(id).join(META_FILE)).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Action of an indexing target from the mailbox before and after the work (spec 6.6).
fn index_action(before: Option<&Seen>, after: Option<&Seen>) -> Action {
    let Some(after) = after else {
        return Action::Failed;
    };
    match after.info.status {
        MailboxStatus::Ready => {}
        MailboxStatus::Missing => return Action::Missing,
        MailboxStatus::Error if after.info.status_reason == Some(StatusReason::Cancelled) => {
            return Action::Cancelled;
        }
        MailboxStatus::Error | MailboxStatus::Stale | MailboxStatus::Indexing => {
            return Action::Failed;
        }
    }
    match before {
        None => Action::Indexed,
        Some(before)
            if before.info.indexed_at != after.info.indexed_at || before.meta != after.meta =>
        {
            Action::Reindexed
        }
        Some(_) => Action::Unchanged,
    }
}

/// Action of an `--embed` target: `worked` tells whether a preparation was queued (rather than
/// the mailbox marked ready at once because its vectors already covered the index).
fn embed_action(after: Option<&SemanticInfo>, worked: bool) -> Action {
    match after.map(|s| s.state) {
        Some(SemanticState::Ready | SemanticState::Partial) if worked => Action::Prepared,
        Some(SemanticState::Ready | SemanticState::Partial) => Action::Unchanged,
        Some(SemanticState::Cancelled | SemanticState::Queued | SemanticState::Running) => {
            Action::Cancelled
        }
        Some(SemanticState::Failed) | None => Action::Failed,
    }
}

/// One line of the result.
#[derive(Debug, Clone)]
struct Row {
    input: String,
    action: Action,
    id: Option<String>,
    info: Option<MailboxInfo>,
    problem: Option<Problem>,
}

/// Rows of indexing targets (`--index`, `--update`, `--reindex`), in target order, one per
/// mailbox (a mailbox concerned by two inputs is reported once) and one per error without a
/// mailbox.
fn index_rows(
    targets: &[Target],
    before: &HashMap<String, Seen>,
    after: &HashMap<String, Seen>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut reported = HashSet::new();
    for target in targets {
        for id in &target.ids {
            if !reported.insert(id.clone()) {
                continue;
            }
            let seen = after.get(id);
            let mut action = index_action(before.get(id), seen);
            let problem = match &target.error {
                Some(error) => {
                    if !action.is_failure() {
                        action = Action::Failed;
                    }
                    Some(Problem::of_error(error))
                }
                None if action.is_failure() => Some(match seen {
                    Some(seen) => Problem::of_status(
                        action,
                        seen.info.status_reason,
                        seen.info.status_message.as_deref(),
                    ),
                    None => Problem::of_status(action, None, None),
                }),
                None => None,
            };
            rows.push(Row {
                input: target.input.clone(),
                action,
                id: Some(id.clone()),
                info: seen.map(|s| s.info.clone()),
                problem,
            });
        }
        if target.ids.is_empty()
            && let Some(error) = &target.error
        {
            rows.push(Row {
                input: target.input.clone(),
                action: Action::Failed,
                id: None,
                info: None,
                problem: Some(Problem::of_error(error)),
            });
        }
    }
    rows
}

/// `--update` and `--reindex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Check,
    Reindex,
}

/// Mailbox arguments resolved against the registry (unknown: exit 1, ambiguous: exit 2), each
/// mailbox once: `(input, id)`. No argument: every registered mailbox, by id.
fn resolve_all(
    invocation: &Invocation,
    mailboxes: &[String],
) -> Result<Vec<(String, String)>, CliError> {
    let (_, registry) = load(invocation)?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if mailboxes.is_empty() {
        for meta in registry.entries() {
            if seen.insert(meta.id.clone()) {
                out.push((meta.id.clone(), meta.id.clone()));
            }
        }
        return Ok(out);
    }
    for arg in mailboxes {
        let meta = resolve_mailbox(&registry, arg)?;
        if seen.insert(meta.id.clone()) {
            out.push((arg.clone(), meta.id.clone()));
        }
    }
    Ok(out)
}

/// `--index` (spec 6.6).
fn index(
    invocation: &Invocation,
    flag: &'static str,
    paths: &[PathBuf],
    entry: Option<&str>,
    embed: bool,
) -> Result<Reply, CliError> {
    // A path that does not exist fails at once; none left: nothing to start.
    let present: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
    if present.is_empty() {
        let targets: Vec<Target> = paths
            .iter()
            .map(|p| Target::failed(input_of(p), not_found(p)))
            .collect();
        let rows = index_rows(&targets, &HashMap::new(), &HashMap::new());
        return Ok(reply(flag, rows, &[], None));
    }
    let session = Session::exclusive(invocation, flag)?;
    session.set_auto_embedding(embed);
    let state = session.state();
    let before = seen_all(state);
    let emitter = session.emitter();
    let mut targets = Vec::new();

    let is_message = |p: &PathBuf| p.is_file() && crate::import::message_kind(p).is_some();
    let is_zip = |p: &PathBuf| p.is_file() && crate::import::archive::is_zip_name(p);
    let messages: Vec<PathBuf> = paths.iter().filter(|p| is_message(p)).cloned().collect();
    let zips: Vec<PathBuf> = paths.iter().filter(|p| is_zip(p)).cloned().collect();
    let grouped = messages.len() >= 2;
    for path in paths {
        if session.interrupted().is_some() {
            break;
        }
        if !path.exists() {
            targets.push(Target::failed(input_of(path), not_found(path)));
            continue;
        }
        if is_zip(path) {
            if zips.first() == Some(path) {
                targets.extend(open_zips(state, &zips, entry, &emitter));
            }
            continue;
        }
        if grouped && is_message(path) {
            if messages.first() == Some(path) {
                let mut target = Target::new(input_of(path));
                match state.open_messages(&messages, Arc::clone(&emitter)) {
                    Ok(info) => {
                        target.started = info.progress.is_some();
                        target.ids.push(info.id);
                    }
                    Err(e) => target.error = Some(e),
                }
                targets.push(target);
            }
            continue;
        }
        targets.push(open_one(state, path, &emitter));
    }
    conclude(session, flag, targets, before, None)
}

fn input_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The error of a path that does not exist, as the engine words it.
fn not_found(path: &Path) -> AppError {
    let error = match std::fs::metadata(path) {
        Err(e) => e,
        Ok(_) => std::io::Error::from(std::io::ErrorKind::NotFound),
    };
    AppError::Io(std::io::Error::new(
        error.kind(),
        format!("{}: {error}", path.display()),
    ))
}

/// Registered folder source of `path`, if any (checked with `check_source_now` rather than
/// opened, which would start a background check).
fn registered_folder(state: &AppState, path: &Path) -> Option<String> {
    let canonical = crate::state::canonical_path(path).ok()?;
    state
        .list()
        .into_iter()
        .find(|info| {
            info.kind.is_folder()
                && info.selected_files.is_none()
                && Path::new(&info.path) == canonical
        })
        .map(|info| info.id)
}

/// A path that is neither a zip nor part of a group of message files.
fn open_one(state: &AppState, path: &Path, emitter: &Arc<dyn Emitter>) -> Target {
    let mut target = Target::new(input_of(path));
    if let Some(id) = registered_folder(state, path) {
        match state.check_source_now(&id, Arc::clone(emitter)) {
            Ok(check) => target.started = check == SourceCheck::Reindexing,
            Err(e) => target.error = Some(e),
        }
        target.ids.push(id);
        return target;
    }
    match state.open_mailbox(path, Arc::clone(emitter)) {
        Ok(info) => {
            target.started = info.progress.is_some();
            target.ids.push(info.id);
        }
        Err(e) => target.error = Some(e),
    }
    target
}

/// Every `.zip` path together (`open_archives`), or the one entry named by `--entry`. Each
/// mailbox goes to the zip holding its first part.
fn open_zips(
    state: &AppState,
    zips: &[PathBuf],
    entry: Option<&str>,
    emitter: &Arc<dyn Emitter>,
) -> Vec<Target> {
    let mut targets: Vec<Target> = zips.iter().map(|z| Target::new(input_of(z))).collect();
    let canonical: Vec<Option<PathBuf>> = zips
        .iter()
        .map(|z| crate::state::canonical_path(z).ok())
        .collect();
    let owner = |info: &MailboxInfo| {
        info.archive_parts
            .iter()
            .find_map(|part| {
                canonical
                    .iter()
                    .position(|c| c.as_deref() == Some(Path::new(&part.path)))
            })
            .unwrap_or(0)
    };
    let opened = match entry {
        Some(name) => zips
            .first()
            .map(|zip| {
                state
                    .open_mailbox_entry(zip, Some(name), Arc::clone(emitter))
                    .map(|info| vec![info])
            })
            .unwrap_or_else(|| Ok(Vec::new())),
        None => state.open_archives(zips, Arc::clone(emitter)),
    };
    let infos = match opened {
        Ok(infos) => infos,
        Err(e) => {
            // The mailboxes opened before the error are still reported.
            let infos: Vec<MailboxInfo> = state
                .list()
                .into_iter()
                .filter(|info| {
                    info.archive_parts.iter().any(|part| {
                        canonical
                            .iter()
                            .any(|c| c.as_deref() == Some(Path::new(&part.path)))
                    })
                })
                .collect();
            if let Some(first) = targets.first() {
                let input = first.input.clone();
                targets.push(Target::failed(input, e));
            }
            infos
        }
    };
    for info in infos {
        let at = owner(&info);
        if let Some(target) = targets.get_mut(at) {
            target.started |= info.progress.is_some();
            target.ids.push(info.id);
        }
    }
    targets
}

/// `--update` (`check_source_now`) and `--reindex` (`reindex`), spec 6.7.
fn update(
    invocation: &Invocation,
    flag: &'static str,
    mailboxes: &[String],
    embed: bool,
    job: Job,
) -> Result<Reply, CliError> {
    let wanted = resolve_all(invocation, mailboxes)?;
    let session = Session::exclusive(invocation, flag)?;
    session.set_auto_embedding(embed);
    let state = session.state();
    let before = seen_all(state);
    let emitter = session.emitter();
    let mut targets = Vec::new();
    for (input, id) in wanted {
        if session.interrupted().is_some() {
            break;
        }
        let mut target = Target::new(input);
        let started = match job {
            Job::Check => state
                .check_source_now(&id, Arc::clone(&emitter))
                .map(|check| check == SourceCheck::Reindexing),
            Job::Reindex => state.reindex(&id, Arc::clone(&emitter)).map(|_| true),
        };
        match started {
            Ok(started) => target.started = started,
            Err(e) => target.error = Some(e),
        }
        target.ids.push(id);
        targets.push(target);
    }
    let kept = (job == Job::Reindex).then_some(KEPT_NOTE);
    conclude(session, flag, targets, before, kept)
}

/// Note of a `--reindex` whose rebuilt index could not replace the previous one (spec 6.7).
const KEPT_NOTE: &str = "could not replace the previous one because another program uses its \
                         files; run --reindex again later";

/// Waits for the jobs, reads the result, finishes the session and builds the reply of an
/// indexing command. `kept`: the note of an `unchanged` target (`--reindex`).
fn conclude(
    session: Session,
    flag: &'static str,
    targets: Vec<Target>,
    before: HashMap<String, Seen>,
    kept: Option<&str>,
) -> Result<Reply, CliError> {
    let waited = session.wait();
    let after = seen_all(session.state());
    let ctx = session.ctx();
    session.finish()?;
    let rows = index_rows(&targets, &before, &after);
    if let Waited::Interrupted(signal) = waited {
        return Err(CliError::Interrupted {
            signal,
            detail: interrupted_detail(&targets, &rows, "indexing of", INDEX_CANCELLED),
        });
    }
    let registry = Registry::load(&ctx.dirs.data);
    let items = items_of(&ctx, &registry, &rows);
    let notes: Vec<String> = match kept {
        Some(kept) => rows
            .iter()
            .filter(|row| row.action == Action::Unchanged)
            .filter_map(|row| row.info.as_ref())
            .map(|info| format!("the rebuilt index of \"{}\" {kept}", clean(&info.name)))
            .collect(),
        None => Vec::new(),
    };
    Ok(reply(flag, rows, &notes, Some(&items)))
}

/// Sentence of an indexing cancelled for a mailbox that had no index to keep.
const INDEX_CANCELLED: &str = "It is marked cancelled: run --reindex to index it again.";

/// Detail of [`CliError::Interrupted`] (spec 8): what was cancelled, mailbox by mailbox.
fn interrupted_detail(targets: &[Target], rows: &[Row], what: &str, lost: &str) -> String {
    let started: HashSet<&str> = targets
        .iter()
        .filter(|t| t.started)
        .flat_map(|t| t.ids.iter().map(String::as_str))
        .collect();
    let sentences: Vec<String> = rows
        .iter()
        .filter_map(|row| {
            let id = row.id.as_deref()?;
            let name = row
                .info
                .as_ref()
                .map_or_else(|| id.to_string(), |info| clean(&info.name));
            match row.action {
                Action::Cancelled | Action::Failed if started.contains(id) => {
                    Some(format!("{what} \"{name}\" was cancelled. {lost}"))
                }
                Action::Unchanged if started.contains(id) => Some(format!(
                    "{what} \"{name}\" was cancelled. Its previous index is kept."
                )),
                _ => None,
            }
        })
        .collect();
    if sentences.is_empty() {
        "the command stopped before its end; what was done so far is kept.".to_string()
    } else {
        sentences.join(" ")
    }
}

/// `list_mailboxes` item of each row, by mailbox id (from `registry`).
fn items_of(ctx: &Ctx, registry: &Registry, rows: &[Row]) -> HashMap<String, Value> {
    rows.iter()
        .filter_map(|row| row.id.as_deref())
        .filter_map(|id| registry.get(id))
        .map(|meta| (meta.id.clone(), tools::mailbox_item(ctx, meta)))
        .collect()
}

/// `--remove` (spec 3: `--yes` required).
fn remove(
    invocation: &Invocation,
    flag: &'static str,
    mailboxes: &[String],
    yes: bool,
) -> Result<Reply, CliError> {
    let wanted = resolve_all(invocation, mailboxes)?;
    if !yes {
        let (_, registry) = load(invocation)?;
        let described: Vec<String> = wanted
            .iter()
            .filter_map(|(_, id)| registry.get(id))
            .map(|meta| {
                format!(
                    "\"{}\" ({})",
                    clean(&crate::mcp::catalog::name_of(meta)),
                    plural(meta.message_count, "message", "messages")
                )
            })
            .collect();
        return Err(CliError::NeedsYes(needs_yes_text(flag, &described)));
    }
    let session = Session::exclusive(invocation, flag)?;
    let state = session.state();
    let ctx = session.ctx();
    let before = seen_all(state);
    // Items taken while the indexes still exist.
    let registry = Registry::load(session.data_dir());
    let mut items = HashMap::new();
    let mut rows = Vec::new();
    for (input, id) in &wanted {
        if session.interrupted().is_some() {
            break;
        }
        if let Some(meta) = registry.get(id) {
            items.insert(id.clone(), tools::mailbox_item(&ctx, meta));
        }
        let info = before.get(id).map(|seen| seen.info.clone());
        let (action, problem) = match state.remove(id) {
            Ok(()) => (Action::Removed, None),
            Err(e) => (Action::Failed, Some(Problem::of_error(&e))),
        };
        rows.push(Row {
            input: input.clone(),
            action,
            id: Some(id.clone()),
            info,
            problem,
        });
    }
    let waited = session.wait();
    session.finish()?;
    if let Waited::Interrupted(signal) = waited {
        let removed = rows.iter().filter(|r| r.action == Action::Removed).count();
        return Err(CliError::Interrupted {
            signal,
            detail: format!(
                "the removal stopped after {} of {}.",
                plural(removed as u64, "mailbox", "mailboxes"),
                wanted.len()
            ),
        });
    }
    Ok(reply(flag, rows, &[], Some(&items)))
}

/// The text of a `--remove` without `--yes`.
fn needs_yes_text(flag: &str, described: &[String]) -> String {
    let (what, their, files) = match described {
        [one] => (format!("the mailbox {one}"), "Its", "file is"),
        several => (
            format!("{} mailboxes: {}", several.len(), several.join(", ")),
            "Their",
            "files are",
        ),
    };
    format!(
        "{flag} would remove {what} from the mailbox list, with the index. {their} tags and \
         folders are set aside and come back when the same {files} opened again. Run the command \
         again with --yes to confirm."
    )
}

/// `--embed`: prepares ready mailboxes for AI search (`model_not_installed` without the model).
fn embed(
    invocation: &Invocation,
    flag: &'static str,
    mailboxes: &[String],
) -> Result<Reply, CliError> {
    let wanted = if mailboxes.is_empty() {
        None
    } else {
        Some(resolve_all(invocation, mailboxes)?)
    };
    let session = Session::exclusive(invocation, flag)?;
    let state = session.state();
    let mut targets = Vec::new();
    match wanted {
        None => {
            if let Err(e) = state.queue_missing_embeddings() {
                session.finish()?;
                return Err(CliError::App(e));
            }
            for info in state.list() {
                if info.status == MailboxStatus::Ready {
                    let mut target = Target::new(info.id.clone());
                    target.started = is_queued(info.semantic.as_ref());
                    target.ids.push(info.id);
                    targets.push(target);
                }
            }
        }
        Some(wanted) => {
            for (input, id) in wanted {
                if session.interrupted().is_some() {
                    break;
                }
                let mut target = Target::new(input);
                match state.queue_embedding(&id) {
                    Ok(()) => {
                        target.started = state
                            .list()
                            .iter()
                            .find(|info| info.id == id)
                            .is_some_and(|info| is_queued(info.semantic.as_ref()));
                    }
                    Err(e) if e.code() == Some(ErrorCode::ModelNotInstalled) => {
                        session.finish()?;
                        return Err(CliError::App(e));
                    }
                    Err(e) => target.error = Some(e),
                }
                target.ids.push(id);
                targets.push(target);
            }
        }
    }
    let waited = session.wait();
    let after: HashMap<String, MailboxInfo> = state
        .list()
        .into_iter()
        .map(|info| (info.id.clone(), info))
        .collect();
    let ctx = session.ctx();
    session.finish()?;
    let rows = embed_rows(&targets, &after);
    if let Waited::Interrupted(signal) = waited {
        return Err(CliError::Interrupted {
            signal,
            detail: interrupted_detail(
                &targets,
                &rows,
                "preparing for AI search of",
                "Run --embed again to finish it.",
            ),
        });
    }
    let registry = Registry::load(&ctx.dirs.data);
    let items = items_of(&ctx, &registry, &rows);
    Ok(reply(flag, rows, &[], Some(&items)))
}

fn is_queued(semantic: Option<&SemanticInfo>) -> bool {
    semantic.is_some_and(|s| matches!(s.state, SemanticState::Queued | SemanticState::Running))
}

fn embed_rows(targets: &[Target], after: &HashMap<String, MailboxInfo>) -> Vec<Row> {
    targets
        .iter()
        .flat_map(|target| {
            target.ids.iter().map(move |id| {
                let info = after.get(id);
                let semantic = info.and_then(|i| i.semantic.as_ref());
                let (action, problem) = match &target.error {
                    Some(error) => (Action::Failed, Some(Problem::of_error(error))),
                    None => {
                        let action = embed_action(semantic, target.started);
                        let problem = action.is_failure().then(|| {
                            Problem::of_status(action, semantic.and_then(|s| s.reason), None)
                        });
                        (action, problem)
                    }
                };
                Row {
                    input: target.input.clone(),
                    action,
                    id: Some(id.clone()),
                    info: info.cloned(),
                    problem,
                }
            })
        })
        .collect()
}

/// The reply of every mailbox command: `{ results }` for `--json`, the table and its sentence
/// for text, one note per failed target and exit 6 when there is one.
fn reply(
    flag: &str,
    rows: Vec<Row>,
    notes: &[String],
    items: Option<&HashMap<String, Value>>,
) -> Reply {
    let item = |row: &Row| {
        row.id
            .as_deref()
            .and_then(|id| items.and_then(|items| items.get(id)))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let results: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut m = Map::new();
            m.insert("input".into(), json!(row.input));
            m.insert("action".into(), json!(row.action.as_str()));
            m.insert("mailbox".into(), item(row));
            if let Some(info) = &row.info {
                m.insert("messages".into(), json!(info.message_count));
                m.insert("errors".into(), json!(info.error_count));
                if let Some(reason) = info.status_reason {
                    m.insert("status_reason".into(), json!(reason));
                }
            }
            if let Some(problem) = &row.problem {
                m.insert(
                    "error".into(),
                    json!({
                        "code": problem.code,
                        "message": problem.message,
                        "params": problem.params,
                    }),
                );
            }
            Value::Object(m)
        })
        .collect();
    let table_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let item = item(row);
            let name = item["name"]
                .as_str()
                .map(str::to_string)
                .or_else(|| row.info.as_ref().map(|i| i.name.clone()))
                .unwrap_or_default();
            let status = item["status"]
                .as_str()
                .map(str::to_string)
                .or_else(|| row.info.as_ref().map(|i| status_label(i.status)))
                .unwrap_or_default();
            let path = row
                .info
                .as_ref()
                .map_or_else(|| row.input.clone(), |i| i.path.clone());
            let (messages, errors) = row.info.as_ref().map_or_else(
                || (String::new(), String::new()),
                |i| (thousands(i.message_count), thousands(i.error_count)),
            );
            vec![
                row.action.as_str().to_string(),
                render::cell(&name),
                status,
                messages,
                errors,
                render::cell(&path),
            ]
        })
        .collect();
    let mut text = if rows.is_empty() {
        String::new()
    } else {
        render::table(
            &["ACTION", "NAME", "STATUS", "MESSAGES", "ERRORS", "PATH"],
            &table_rows,
        )
    };
    text.push_str(&summary(flag, &rows));
    text.push('\n');
    let mut reply = Reply::text(json!({ "results": results }), text);
    for note in notes {
        reply = reply.note(note.clone());
    }
    let mut failed = false;
    for row in rows.iter().filter(|row| row.action.is_failure()) {
        failed = true;
        let problem = row
            .problem
            .clone()
            .unwrap_or_else(|| Problem::of_status(row.action, None, None));
        reply = reply.note(format!(
            "{}: {}: {}",
            clean(&row.input),
            problem.code,
            clean(&problem.message)
        ));
    }
    if failed { reply.failed() } else { reply }
}

fn status_label(status: MailboxStatus) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Closing sentence of the table, for example `Indexed 2 mailboxes, 1 failed (482,113
/// messages, 12 errors).`
fn summary(flag: &str, rows: &[Row]) -> String {
    if rows.is_empty() {
        return match flag {
            "--embed" => "No mailbox is ready for AI search.".to_string(),
            _ => "No mailbox to process.".to_string(),
        };
    }
    let mut clauses = Vec::new();
    for action in Action::ALL {
        let n = rows.iter().filter(|row| row.action == action).count() as u64;
        if n == 0 {
            continue;
        }
        let clause = if clauses.is_empty() {
            let mailboxes = plural(n, "mailbox", "mailboxes");
            match action {
                Action::Indexed => format!("Indexed {mailboxes}"),
                Action::Reindexed => format!("Reindexed {mailboxes}"),
                Action::Prepared => format!("Prepared {mailboxes} for AI search"),
                Action::Removed => format!("Removed {mailboxes}"),
                other => format!("{n} {} {}", noun(n), other.as_str()),
            }
        } else {
            format!("{n} {}", action.as_str())
        };
        clauses.push(clause);
    }
    let counted: Vec<&MailboxInfo> = rows
        .iter()
        .filter(|row| !row.action.is_failure())
        .filter_map(|row| row.info.as_ref())
        .collect();
    let messages: u64 = counted.iter().map(|i| i.message_count).sum();
    let errors: u64 = counted.iter().map(|i| i.error_count).sum();
    let mut totals = plural(messages, "message", "messages");
    if errors > 0 {
        totals.push_str(&format!(", {}", plural(errors, "error", "errors")));
    }
    format!("{} ({totals}).", clauses.join(", "))
}

fn noun(n: u64) -> &'static str {
    if n == 1 { "mailbox" } else { "mailboxes" }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

/// `482113` as `482,113`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn info(id: &str, status: MailboxStatus, indexed_at: Option<i64>) -> MailboxInfo {
        MailboxInfo {
            id: id.to_string(),
            path: format!("/mail/{id}.mbox"),
            name: id.to_string(),
            kind: Default::default(),
            size_bytes: 10,
            modified_at: 1,
            status,
            status_message: None,
            status_reason: None,
            message_count: 1200,
            error_count: 3,
            indexed_at,
            date_min: None,
            date_max: None,
            labels: Vec::new(),
            progress: None,
            selected_files: None,
            warnings: Vec::new(),
            archive_parts: Vec::new(),
            semantic: None,
            source: Default::default(),
        }
    }

    fn seen(info: MailboxInfo, meta: Option<(u64, SystemTime)>) -> Seen {
        Seen { info, meta }
    }

    #[test]
    fn actions_come_from_the_mailbox_before_and_after() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let t1 = t0 + Duration::from_millis(5);
        let ready = |at, meta| seen(info("a", MailboxStatus::Ready, Some(at)), meta);
        assert_eq!(index_action(None, Some(&ready(5, None))), Action::Indexed);
        assert_eq!(
            index_action(
                Some(&ready(5, Some((9, t0)))),
                Some(&ready(5, Some((9, t0))))
            ),
            Action::Unchanged
        );
        // Same second, rewritten metadata: rebuilt.
        assert_eq!(
            index_action(
                Some(&ready(5, Some((9, t0)))),
                Some(&ready(5, Some((9, t1))))
            ),
            Action::Reindexed
        );
        assert_eq!(
            index_action(Some(&ready(5, None)), Some(&ready(6, None))),
            Action::Reindexed
        );
        let mut cancelled = info("a", MailboxStatus::Error, None);
        cancelled.status_reason = Some(StatusReason::Cancelled);
        assert_eq!(
            index_action(None, Some(&seen(cancelled, None))),
            Action::Cancelled
        );
        let missing = seen(info("a", MailboxStatus::Missing, Some(5)), None);
        assert_eq!(
            index_action(Some(&ready(5, None)), Some(&missing)),
            Action::Missing
        );
        let error = seen(info("a", MailboxStatus::Error, None), None);
        assert_eq!(index_action(None, Some(&error)), Action::Failed);
        assert_eq!(index_action(None, None), Action::Failed);
    }

    #[test]
    fn embedding_actions_tell_a_preparation_from_a_mailbox_already_covered() {
        let semantic = |state| SemanticInfo {
            state,
            done: 1,
            total: 1,
            failed: 0,
            reason: None,
        };
        let ready = semantic(SemanticState::Ready);
        assert_eq!(embed_action(Some(&ready), true), Action::Prepared);
        assert_eq!(embed_action(Some(&ready), false), Action::Unchanged);
        let partial = semantic(SemanticState::Partial);
        assert_eq!(embed_action(Some(&partial), true), Action::Prepared);
        let cancelled = semantic(SemanticState::Cancelled);
        assert_eq!(embed_action(Some(&cancelled), true), Action::Cancelled);
        let failed = semantic(SemanticState::Failed);
        assert_eq!(embed_action(Some(&failed), true), Action::Failed);
        assert_eq!(embed_action(None, false), Action::Failed);
    }

    #[test]
    fn rows_report_each_mailbox_once_and_errors_without_a_mailbox() {
        let mut after = HashMap::new();
        after.insert(
            "a".to_string(),
            seen(info("a", MailboxStatus::Ready, Some(5)), None),
        );
        let mut first = Target::new("one.mbox");
        first.ids.push("a".to_string());
        let mut again = Target::new("again.mbox");
        again.ids.push("a".to_string());
        let absent = Target::failed(
            "absent.mbox",
            AppError::coded(ErrorCode::ArchiveHasNoMailbox, []),
        );
        let rows = index_rows(&[first, again, absent], &HashMap::new(), &after);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].action, Action::Indexed);
        assert_eq!(rows[1].action, Action::Failed);
        assert_eq!(rows[1].input, "absent.mbox");
        assert_eq!(
            rows[1].problem.as_ref().map(|p| p.code.as_str()),
            Some("archive_has_no_mailbox")
        );
    }

    #[test]
    fn the_reply_prints_a_table_a_sentence_and_one_note_per_failure() {
        let ready = info("inbox", MailboxStatus::Ready, Some(5));
        let mut missing = info("old", MailboxStatus::Missing, Some(5));
        missing.status_reason = Some(StatusReason::Missing);
        let rows = vec![
            Row {
                input: "inbox".into(),
                action: Action::Indexed,
                id: Some("inbox".into()),
                info: Some(ready),
                problem: None,
            },
            Row {
                input: "old".into(),
                action: Action::Missing,
                id: Some("old".into()),
                info: Some(missing.clone()),
                problem: Some(Problem::of_status(
                    Action::Missing,
                    missing.status_reason,
                    None,
                )),
            },
        ];
        let reply = reply("--update", rows, &[], None);
        assert_eq!(reply.exit, super::super::EXIT_JOB_FAILED);
        let super::super::Stdout::Text(text) = &reply.text else {
            panic!("text");
        };
        assert!(text.starts_with("ACTION"), "{text}");
        assert!(text.contains("1,200"), "{text}");
        assert!(
            text.ends_with("Indexed 1 mailbox, 1 missing (1,200 messages, 3 errors).\n"),
            "{text}"
        );
        assert_eq!(reply.notes.len(), 1);
        assert!(
            reply.notes[0].starts_with("old: missing: "),
            "{:?}",
            reply.notes
        );
        assert_eq!(reply.json["results"][0]["action"], "indexed");
        assert_eq!(reply.json["results"][0]["messages"], 1200);
        assert!(reply.json["results"][0]["mailbox"].is_null());
        assert_eq!(reply.json["results"][1]["status_reason"], "missing");
        assert_eq!(reply.json["results"][1]["error"]["code"], "missing");
    }

    #[test]
    fn summaries_and_confirmation_texts() {
        assert_eq!(summary("--update", &[]), "No mailbox to process.");
        assert_eq!(thousands(482_113), "482,113");
        assert_eq!(thousands(12), "12");
        let one = needs_yes_text("--remove", &["\"inbox\" (30 messages)".to_string()]);
        assert!(one.starts_with("--remove would remove the mailbox \"inbox\" (30 messages)"));
        assert!(one.contains("Its tags and folders are set aside"));
        assert!(one.ends_with("again with --yes to confirm."));
        let two = needs_yes_text(
            "--remove",
            &["\"a\" (1 message)".into(), "\"b\" (2 messages)".into()],
        );
        assert!(two.contains("2 mailboxes: \"a\" (1 message), \"b\" (2 messages)"));
        assert!(two.contains("same files are opened again"));
    }
}
