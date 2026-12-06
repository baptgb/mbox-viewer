//! `--extract`, private (spec `docs/superpowers/specs/2026-12-06-cli-complete-design.md`,
//! sections 4.6 and 6.9): exports the messages matching a query straight from mail files or zip
//! archives, without adding them to the library.
//!
//! - When every path is a mailbox registered and `ready` in the user's data folder, the messages
//!   are exported from its indexes through the read-only catalog (`indexed: false`): no session,
//!   no lock, nothing written in the data folder.
//! - Otherwise a private session indexes the paths in its own `mbox-viewer-extract-<random>`
//!   work folder (grouped like `--index`), waits, exports one file per resulting mailbox through
//!   [`export_mailbox`], and deletes the work folder, also after a failure or a signal.
//!
//! Every export is checked against the user's registry too, so `--out` can never replace the
//! mail of a registered mailbox. Every refusal that can be known before writing (the caps, an
//! existing or shared destination) is checked for all mailboxes first, so it writes nothing; a
//! failure found only while writing leaves the other files written and is reported with them
//! (exit 6).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization as _;

use super::args::ExtractCmd;
use super::{
    CliError, ExportRequest, Invocation, Reply, Session, Signal, Waited, clean, export_mailbox,
    load, refuse_mailbox_source, render, resolve_mailbox,
};
use crate::error::AppError;
use crate::mcp::catalog::{ReadyMailbox, Registry, name_of, status_of};
use crate::mcp::export_tool::{self, ExportProblem, Selection};
use crate::mcp::tools::{self, Ctx};
use crate::messages::ErrorCode;
use crate::state::{MailboxInfo, MailboxMeta, StatusReason};

/// Added to the notes of a source stopped by a full disk.
const WORK_DIR_HINT: &str = "use --work-dir to extract on another disk";

pub fn run(invocation: &Invocation, command: &ExtractCmd) -> Result<Reply, CliError> {
    let (user_ctx, user_registry) = load(invocation)?;
    check_out(&user_ctx, &command.out)?;
    if let Some(mailboxes) = registered(&user_ctx, &user_registry, command) {
        let sources: Vec<Value> = mailboxes
            .iter()
            .map(|mailbox| tools::mailbox_item(&user_ctx, &mailbox.meta))
            .collect();
        let exported = export_all(&user_ctx, &[&user_registry], &mailboxes, command, &|| None)?;
        return reply(false, sources, exported, Vec::new());
    }
    check_work_dir(&user_ctx, command.work_dir.as_deref())?;
    let session = Session::private(invocation, command.flag(), command.work_dir.as_deref())?;
    // Every index handle of the work folder is dropped inside `extract`, before `finish`
    // deletes the folder (Windows cannot delete mapped files).
    let outcome = extract(&session, &user_registry, command);
    session.finish()?;
    outcome
}

/// Indexes the paths in the private session, then exports every resulting mailbox.
fn extract(
    session: &Session,
    user_registry: &Registry,
    command: &ExtractCmd,
) -> Result<Reply, CliError> {
    let mut order: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for (input, result) in open_all(session, command) {
        match result {
            Ok(infos) => order.extend(infos.into_iter().map(|info| info.id)),
            Err(error) => failures.push(open_failure(&input, error)),
        }
    }
    if let Waited::Interrupted(signal) = session.wait() {
        return Err(interrupted(signal, &[]));
    }
    let ctx = session.ctx();
    let registry = Registry::load(session.data_dir());
    let infos = session.state().list();
    let mut metas: Vec<&MailboxMeta> = Vec::new();
    for meta in order
        .iter()
        .filter_map(|id| registry.get(id))
        .chain(registry.entries())
    {
        if !metas.iter().any(|m| m.id == meta.id) {
            metas.push(meta);
        }
    }
    let sources: Vec<Value> = metas
        .iter()
        .map(|meta| tools::mailbox_item(&ctx, meta))
        .collect();
    let mut ready = Vec::new();
    for meta in metas {
        let status = status_of(&ctx.dirs.data, meta);
        if status != "ready" {
            failures.push(index_failure(
                meta,
                status,
                infos.iter().find(|i| i.id == meta.id),
            ));
            continue;
        }
        match ReadyMailbox::open(&ctx.dirs.data, meta) {
            Ok(mailbox) => ready.push(mailbox),
            Err(_) => failures.push(format!(
                "the index of \"{}\" cannot be read, so it was not exported",
                clean(&name_of(meta))
            )),
        }
    }
    let exported = export_all(&ctx, &[&registry, user_registry], &ready, command, &|| {
        session.interrupted()
    })?;
    reply(true, sources, exported, failures)
}

/// Opens the paths with the rules of `--index` (spec section 6.6): every `.zip` together
/// through `open_archives` (all their mailbox entries, split parts joined) unless `--entry`
/// names one entry of the single zip, two or more `.eml` / `.emlx` files as one mailbox, and
/// every other path on its own. Returns the mailboxes opened per input.
fn open_all(
    session: &Session,
    command: &ExtractCmd,
) -> Vec<(PathBuf, Result<Vec<MailboxInfo>, AppError>)> {
    let state = session.state();
    let emitter = session.emitter();
    if let Some(entry) = &command.entry {
        return command
            .paths
            .iter()
            .map(|path| {
                let opened = state
                    .open_mailbox_entry(path, Some(entry), emitter.clone())
                    .map(|info| vec![info]);
                (path.clone(), opened)
            })
            .collect();
    }
    let is_message = |p: &PathBuf| p.is_file() && crate::import::message_kind(p).is_some();
    let is_archive = |p: &PathBuf| p.is_file() && crate::import::archive::is_zip_name(p);
    let messages: Vec<PathBuf> = command
        .paths
        .iter()
        .filter(|p| is_message(p))
        .cloned()
        .collect();
    let archives: Vec<PathBuf> = command
        .paths
        .iter()
        .filter(|p| is_archive(p))
        .cloned()
        .collect();
    let grouped = messages.len() >= 2;
    let (mut archives_done, mut messages_done) = (false, false);
    let mut results = Vec::new();
    for path in &command.paths {
        // The cancellation of a signal does not reach the openings started after it.
        if session.interrupted().is_some() {
            break;
        }
        if is_archive(path) {
            if !archives_done {
                archives_done = true;
                results.push((
                    path.clone(),
                    state.open_archives(&archives, emitter.clone()),
                ));
            }
            continue;
        }
        if grouped && is_message(path) {
            if !messages_done {
                messages_done = true;
                let opened = state
                    .open_messages(&messages, emitter.clone())
                    .map(|info| vec![info]);
                results.push((path.clone(), opened));
            }
            continue;
        }
        let opened = state
            .open_mailbox(path, emitter.clone())
            .map(|info| vec![info]);
        results.push((path.clone(), opened));
    }
    results
}

/// The ready mailboxes of the user's data folder that the paths designate, when every path
/// designates some (spec section 6.9, step 1); `None` when one does not, or one is not ready.
fn registered(ctx: &Ctx, registry: &Registry, command: &ExtractCmd) -> Option<Vec<ReadyMailbox>> {
    let given: Vec<PathBuf> = command
        .paths
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
    let mut metas: Vec<&MailboxMeta> = Vec::new();
    for path in &command.paths {
        for meta in designated(registry, path, command.entry.as_deref(), &given)? {
            if !metas.iter().any(|m| m.id == meta.id) {
                metas.push(meta);
            }
        }
    }
    metas
        .into_iter()
        .map(|meta| {
            if status_of(&ctx.dirs.data, meta) != "ready" {
                return None;
            }
            ReadyMailbox::open(&ctx.dirs.data, meta).ok()
        })
        .collect()
}

/// Registered mailboxes of one path. An existing file or folder designates the mailboxes whose
/// source it is (a zip: one mailbox for each of its mailbox entries, or for the `--entry`
/// one, each of whose archives is among the paths `given`); any other argument is resolved as
/// an id or a name (spec section 5.1, rule 5). `None` when something is not registered.
fn designated<'r>(
    registry: &'r Registry,
    path: &Path,
    entry: Option<&str>,
    given: &[PathBuf],
) -> Option<Vec<&'r MailboxMeta>> {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return resolve_mailbox(registry, path.to_str()?)
            .ok()
            .map(|m| vec![m]);
    };
    let same = |source: &str| {
        std::fs::canonicalize(source).is_ok_and(|c| c == canonical)
            || Path::new(source) == canonical
    };
    if canonical.is_file() && crate::import::archive::is_zip_name(&canonical) {
        let entries: Vec<String> = match entry {
            Some(entry) => vec![entry.to_string()],
            None => crate::import::archive::list_archive(&canonical)
                .ok()?
                .entries
                .into_iter()
                .map(|e| e.name)
                .collect(),
        };
        let mut found: Vec<&MailboxMeta> = Vec::new();
        for name in &entries {
            let meta = registry.entries().iter().find(|meta| {
                meta.archive.as_ref().is_some_and(|archive| {
                    archive
                        .parts
                        .iter()
                        .any(|part| part.entry == *name && same(&part.path))
                        && archive.parts.iter().all(|part| {
                            std::fs::canonicalize(&part.path).is_ok_and(|c| given.contains(&c))
                        })
                })
            })?;
            if !found.iter().any(|m| m.id == meta.id) {
                found.push(meta);
            }
        }
        return (!found.is_empty()).then_some(found);
    }
    let found: Vec<&MailboxMeta> = registry
        .entries()
        .iter()
        .filter(|meta| !meta.selection && meta.archive.is_none() && same(&meta.path))
        .collect();
    (!found.is_empty()).then_some(found)
}

/// What [`export_all`] did: the `export_messages` results of the files written, their
/// `--export` lines, the notes (query warnings, mailboxes without a match) and the mailboxes
/// whose export failed while writing, with their error.
struct Exported {
    values: Vec<Value>,
    lines: String,
    notes: Vec<String>,
    errors: Vec<(String, CliError)>,
}

/// Exports the messages matching `--query` from every mailbox: one file each. Nothing is
/// written when [`plan_exports`] refuses the extraction. A mailbox without a match is left out.
/// A failure found only while writing does not stop the other mailboxes: it is kept in
/// [`Exported::errors`] for [`reply`].
fn export_all(
    ctx: &Ctx,
    protect: &[&Registry],
    mailboxes: &[ReadyMailbox],
    command: &ExtractCmd,
    interrupted_by: &dyn Fn() -> Option<Signal>,
) -> Result<Exported, CliError> {
    if command.file_name.is_some() && mailboxes.len() > 1 {
        let names: Vec<String> = mailboxes
            .iter()
            .map(|m| format!("\"{}\"", clean(&m.name)))
            .collect();
        return Err(CliError::Usage(format!(
            "--file-name names one file, but the paths hold {} mailboxes ({}): leave it out to \
             name each file after its mailbox",
            mailboxes.len(),
            names.join(", ")
        )));
    }
    let selection = Selection::Query(command.query.clone());
    let mut exported = Exported {
        values: Vec::new(),
        lines: String::new(),
        notes: Vec::new(),
        errors: Vec::new(),
    };
    let chosen = plan_exports(
        ctx,
        protect,
        mailboxes,
        command,
        &selection,
        crate::export::MAX_EXPORT_BYTES,
        &mut exported.notes,
    )?;
    let request = ExportRequest {
        selection,
        format: command.format,
        out: command.out.clone(),
        file_name: command.file_name.clone(),
        overwrite: command.overwrite,
    };
    for mailbox in chosen {
        if let Some(signal) = interrupted_by() {
            return Err(interrupted(signal, &exported.values));
        }
        match export_mailbox(ctx, protect, mailbox, &request) {
            Ok(value) => {
                let rendered = render::export(&value);
                exported.lines.push_str(&rendered.stdout);
                exported.notes.extend(rendered.stderr);
                exported.values.push(value);
            }
            Err(error) => exported.errors.push((clean(&mailbox.name), error)),
        }
    }
    Ok(exported)
}

/// The mailboxes to export, once every refusal that can be known before writing is checked,
/// so that a refusal writes nothing: a mailbox with more than 10,000 matching messages or more
/// than `max_bytes` of them, and a destination that is a folder, replaces the mail of a
/// registered mailbox, is also the destination of another mailbox, or exists without
/// `--overwrite`. A mailbox without a match is left out, with a note in `notes` when there are
/// several.
fn plan_exports<'m>(
    ctx: &Ctx,
    protect: &[&Registry],
    mailboxes: &'m [ReadyMailbox],
    command: &ExtractCmd,
    selection: &Selection,
    max_bytes: u64,
    notes: &mut Vec<String>,
) -> Result<Vec<&'m ReadyMailbox>, CliError> {
    let mut chosen = Vec::new();
    for mailbox in mailboxes {
        match export_tool::plan(mailbox, selection) {
            Err(ExportProblem::NoMatch) => {
                if mailboxes.len() > 1 {
                    notes.push(format!(
                        "no message of \"{}\" matches the query, so it was not exported",
                        clean(&mailbox.name)
                    ));
                }
            }
            Err(ExportProblem::TooMany(count)) => return Err(too_many(mailbox, count)),
            Ok(plan) => {
                if selection_bytes(mailbox, &plan.ids).is_some_and(|bytes| bytes > max_bytes) {
                    return Err(too_large(mailbox));
                }
                chosen.push(mailbox);
            }
            // Any other problem is reported by the export itself.
            Err(_) => chosen.push(mailbox),
        }
    }
    let dir = check_out(ctx, &command.out)?;
    let other = if chosen.len() == 1 {
        "another --file-name or --out folder"
    } else {
        "another --out folder"
    };
    let mut taken: Vec<(String, &ReadyMailbox)> = Vec::new();
    for &mailbox in &chosen {
        let name =
            export_tool::export_name(command.file_name.as_deref(), command.format, &mailbox.name)
                .map_err(|sentence| CliError::Usage(format!("--file-name: {sentence}")))?;
        let dest = dir.join(&name);
        let shown = clean(&dest.to_string_lossy());
        if dest.is_dir() {
            return Err(CliError::Output(format!(
                "{shown} is a folder, so nothing was exported: choose {other}"
            )));
        }
        for registry in protect {
            refuse_mailbox_source(ctx, registry, &dest, "the command line", "--out")?;
        }
        // Case-insensitive file systems (macOS, Windows) give both names one file.
        let key = name.nfc().collect::<String>().to_lowercase();
        if let Some((_, first)) = taken.iter().find(|(k, _)| *k == key) {
            return Err(CliError::Output(format!(
                "\"{}\" and \"{}\" would both be exported to {shown}, so nothing was exported: \
                 extract them in separate runs, each with another --out folder",
                clean(&first.name),
                clean(&mailbox.name)
            )));
        }
        if !command.overwrite && dest.symlink_metadata().is_ok() {
            return Err(CliError::Output(format!(
                "{shown} already exists, so nothing was exported: pass --overwrite to replace \
                 it, or choose {other}"
            )));
        }
        taken.push((key, mailbox));
    }
    Ok(chosen)
}

/// Bytes of the messages `ids` as the export counts them (their raw length); `None` when a
/// location cannot be read (the export then reports the problem).
fn selection_bytes(mailbox: &ReadyMailbox, ids: &[u64]) -> Option<u64> {
    ids.iter().try_fold(0u64, |sum, &id| {
        mailbox
            .location(id)
            .ok()
            .map(|(_, length)| sum.saturating_add(length))
    })
}

/// The reply of `--extract` (spec section 7.1): exit 6 when a source failed or an export failed
/// while writing, the result still printed with the files written; stderr names each failure
/// and, after an export failure, the files already written. When nothing was written, the first
/// export failure is the error (its own exit code, stdout empty). Nothing exported and nothing
/// failed: no message matches the query (exit 1).
fn reply(
    indexed: bool,
    sources: Vec<Value>,
    exported: Exported,
    failures: Vec<String>,
) -> Result<Reply, CliError> {
    let Exported {
        values,
        lines,
        notes,
        mut errors,
    } = exported;
    if values.is_empty() {
        if !errors.is_empty() {
            return Err(errors.swap_remove(0).1);
        }
        if failures.is_empty() {
            return Err(CliError::Refused(
                "no message matches the query, so nothing was exported".to_string(),
            ));
        }
    }
    let failed = !failures.is_empty() || !errors.is_empty();
    let written =
        (!errors.is_empty()).then(|| format!("already written: {}.", paths(&values).join(", ")));
    let json = json!({ "indexed": indexed, "sources": sources, "exports": values });
    let mut reply = Reply::text(json, lines);
    let export_failures = errors
        .into_iter()
        .map(|(name, error)| format!("\"{name}\" was not exported: {}", error.text()));
    for note in notes
        .into_iter()
        .chain(failures)
        .chain(export_failures)
        .chain(written)
    {
        reply = reply.note(note);
    }
    Ok(if failed { reply.failed() } else { reply })
}

/// Paths of the export files written, from their `export_messages` results.
fn paths(written: &[Value]) -> Vec<String> {
    written
        .iter()
        .filter_map(|v| v["path"].as_str().map(clean))
        .collect()
}

/// `--out`: an existing folder outside the data and logs folders of `ctx` (checked against the
/// user's folders first, then against the private work folder); its canonical path.
fn check_out(ctx: &Ctx, out: &Path) -> Result<PathBuf, CliError> {
    let shown = clean(&out.to_string_lossy());
    let dir = std::fs::canonicalize(out)
        .ok()
        .filter(|d| d.is_dir())
        .ok_or_else(|| {
            CliError::Usage(format!("--out must be an existing folder (got {shown})"))
        })?;
    if inside_app_folders(ctx, &dir) {
        return Err(CliError::Usage(format!(
            "--out cannot be inside the data folder of Mbox Viewer (got {shown})"
        )));
    }
    Ok(dir)
}

/// `--work-dir` never lies inside the user's data or logs folders: the extraction writes
/// nothing there.
fn check_work_dir(ctx: &Ctx, work_dir: Option<&Path>) -> Result<(), CliError> {
    let Some(work_dir) = work_dir else {
        return Ok(());
    };
    match std::fs::canonicalize(work_dir) {
        Ok(dir) if inside_app_folders(ctx, &dir) => Err(CliError::Usage(format!(
            "--work-dir cannot be inside the data folder of Mbox Viewer (got {})",
            clean(&work_dir.to_string_lossy())
        ))),
        // A missing folder is reported by the session.
        _ => Ok(()),
    }
}

fn inside_app_folders(ctx: &Ctx, dir: &Path) -> bool {
    [&ctx.dirs.data, &ctx.dirs.logs]
        .into_iter()
        .any(|app_dir| std::fs::canonicalize(app_dir).is_ok_and(|app_dir| dir.starts_with(app_dir)))
}

/// Note of a path that could not be opened.
fn open_failure(input: &Path, error: AppError) -> String {
    let disk_full = error.code() == Some(ErrorCode::NotEnoughDiskSpace);
    let mut note = format!(
        "{} could not be opened: {}",
        clean(&input.to_string_lossy()),
        CliError::App(error).text()
    );
    if disk_full {
        note.push_str(&format!("; {WORK_DIR_HINT}"));
    }
    note
}

/// Note of a mailbox whose indexing did not end `ready`.
fn index_failure(meta: &MailboxMeta, status: &str, info: Option<&MailboxInfo>) -> String {
    let reason = info.and_then(|i| i.status_reason);
    let detail = match (reason, info.and_then(|i| i.status_message.as_deref())) {
        (Some(reason), _) => {
            let code = serde_json::to_value(reason)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            format!("{code}: {}", reason.message())
        }
        (None, Some(message)) => clean(message),
        (None, None) => status.to_string(),
    };
    let mut note = format!(
        "\"{}\" could not be indexed ({status}), so it was not exported: {detail}",
        clean(&name_of(meta))
    );
    if reason == Some(StatusReason::NotEnoughDiskSpace) {
        note.push_str(&format!("; {WORK_DIR_HINT}"));
    }
    note
}

/// `export_too_large` (exit 1, like `export_too_many`): the query must be narrowed.
fn too_large(mailbox: &ReadyMailbox) -> CliError {
    let code = ErrorCode::ExportTooLarge;
    let gib = crate::export::MAX_EXPORT_BYTES / (1024 * 1024 * 1024);
    CliError::Refused(format!(
        "{}: {} in \"{}\". Narrow the query, for example with after: and before:, so that each \
         mailbox holds at most {gib} GiB of matching messages; nothing was exported.",
        code.as_str(),
        code.render(&crate::messages::Params::new()),
        clean(&mailbox.name)
    ))
}

/// `export_too_many` (exit 1): the query must be narrowed.
fn too_many(mailbox: &ReadyMailbox, count: Option<u64>) -> CliError {
    let code = ErrorCode::ExportTooMany;
    let max = crate::export::MAX_EXPORT_MESSAGES;
    let params = crate::messages::params([("max", max.to_string())]);
    let matched = count.map_or_else(String::new, |n| format!(" ({n} messages match)"));
    CliError::Refused(format!(
        "{}: {} in \"{}\"{matched}. Narrow the query, for example with after: and before:, so \
         that each mailbox holds at most {max} matching messages; nothing was exported.",
        code.as_str(),
        code.render(&params),
        clean(&mailbox.name)
    ))
}

/// A signal stopped the extraction: the work folder is deleted by `finish`.
fn interrupted(signal: Signal, written: &[Value]) -> CliError {
    let paths = paths(written);
    let detail = if paths.is_empty() {
        "the extraction was cancelled and its work folder deleted; nothing was exported."
            .to_string()
    } else {
        format!(
            "the extraction was cancelled and its work folder deleted; already written: {}.",
            paths.join(", ")
        )
    };
    CliError::Interrupted { signal, detail }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::export::ExportFormat;
    use crate::index::indexer::IndexingProgress;
    use crate::mcp::paths::Dirs;
    use crate::state::{AppState, Emitter, MailboxStatus};

    #[derive(Default)]
    struct Done {
        infos: Mutex<Vec<MailboxInfo>>,
        changed: Condvar,
    }

    impl Emitter for Done {
        fn emit_progress(&self, _progress: &IndexingProgress) {}
        fn emit_mailbox(&self, mailbox: &MailboxInfo) {
            self.infos.lock().expect("lock").push(mailbox.clone());
            self.changed.notify_all();
        }
    }

    /// The fixture indexed in a data folder of `tmp`: the context, its registry and the id.
    fn indexed(tmp: &Path) -> (Ctx, Registry, String) {
        let data = tmp.join("data");
        let source = tmp.join("sample.mbox");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gmail-takeout-sample.mbox"),
            &source,
        )
        .expect("copy fixture");
        let state = AppState::new(data.clone());
        let done = Arc::new(Done::default());
        let info = state.open_mailbox(&source, done.clone()).expect("open");
        if info.status != MailboxStatus::Ready {
            let guard = done.infos.lock().expect("lock");
            let (_guard, timeout) = done
                .changed
                .wait_timeout_while(guard, Duration::from_secs(60), |infos| {
                    !infos
                        .iter()
                        .any(|m| m.id == info.id && m.status != MailboxStatus::Indexing)
                })
                .expect("wait");
            assert!(!timeout.timed_out(), "indexing not finished");
        }
        drop(state);
        let ctx = Ctx {
            dirs: Dirs::resolve(Some(&data)).expect("dirs"),
            token: String::new(),
            written: Default::default(),
        };
        (ctx, Registry::load(&data), info.id)
    }

    fn command(out: &Path) -> ExtractCmd {
        ExtractCmd {
            paths: Vec::new(),
            entry: None,
            query: String::new(),
            out: out.to_path_buf(),
            format: ExportFormat::Mbox,
            file_name: None,
            overwrite: false,
            work_dir: None,
        }
    }

    #[test]
    fn the_byte_cap_is_checked_before_anything_is_written() {
        let tmp = tempfile::tempdir().expect("tmp");
        let (ctx, registry, id) = indexed(tmp.path());
        let mailbox =
            ReadyMailbox::open(&ctx.dirs.data, registry.get(&id).expect("meta")).expect("ready");
        let out = tmp.path().join("out");
        std::fs::create_dir(&out).expect("out");
        let command = command(&out);
        let selection = Selection::Query(String::new());
        let mailboxes = [mailbox];
        let mut notes = Vec::new();

        let refused = plan_exports(
            &ctx,
            &[&registry],
            &mailboxes,
            &command,
            &selection,
            100,
            &mut notes,
        );
        let Err(CliError::Refused(text)) = refused else {
            panic!("refused: {:?}", refused.map(|m| m.len()));
        };
        assert!(text.starts_with("export_too_large: "), "{text}");
        assert!(text.contains("nothing was exported"), "{text}");

        let chosen = plan_exports(
            &ctx,
            &[&registry],
            &mailboxes,
            &command,
            &selection,
            crate::export::MAX_EXPORT_BYTES,
            &mut notes,
        )
        .expect("planned");
        assert_eq!(chosen.len(), 1);
        assert!(std::fs::read_dir(&out).expect("out").next().is_none());
    }
}
