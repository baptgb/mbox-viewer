//! Mailbox commands of the command line (`--index`, `--update`, `--reindex`, `--remove`,
//! `--embed`; spec `docs/superpowers/specs/2026-12-06-cli-complete-design.md`, sections 4.3, 6.6,
//! 6.7, 7 and 8): the built binary runs with the debug-only `--data-dir` on a temporary data
//! folder. Every wait reads a pipe of the child process: no sleep.

mod common;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Output;

use common::{command, env, generated_mbox, hold_lock, snapshot, spawn};
use mbox_viewer_lib::state::instance::{self, LockOwner, OWNER_FILE, OwnerKind};
use serde_json::Value;

const FIXTURE: &str = "tests/fixtures/gmail-takeout-sample.mbox";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

/// A fresh temporary folder: `data` (not created) and a copy of the Takeout fixture.
struct Fresh {
    tmp: tempfile::TempDir,
    data: PathBuf,
    mbox: PathBuf,
}

fn fresh() -> Fresh {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let mbox = tmp.path().join("inbox.mbox");
    std::fs::copy(fixture(FIXTURE), &mbox).expect("copy fixture");
    Fresh { tmp, data, mbox }
}

fn run(data: &Path, args: &[&str]) -> Output {
    command(data, args).output().expect("run mbox-viewer")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Run with `--json`: exit code, parsed stdout and stderr.
fn json(data: &Path, args: &[&str]) -> (i32, Value, String) {
    let mut with_json = args.to_vec();
    with_json.push("--json");
    let output = run(data, &with_json);
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: stdout is not JSON ({e}): {:?} / stderr {}",
            String::from_utf8_lossy(&output.stdout),
            stderr(&output)
        )
    });
    (output.status.code().unwrap_or(-1), value, stderr(&output))
}

/// Successful run with `--json`: the results.
fn results(data: &Path, args: &[&str]) -> Vec<Value> {
    let (code, value, err) = json(data, args);
    assert_eq!(code, 0, "{args:?}: {err}");
    value["results"].as_array().expect("results").clone()
}

fn s(path: &Path) -> &str {
    path.to_str().expect("UTF-8 path")
}

/// The lock of `data` is free and no owner note is left.
fn released(data: &Path) {
    assert!(!data.join(OWNER_FILE).exists(), "owner note left");
    let guard = instance::try_acquire(data, &LockOwner::command_line("--test"));
    assert!(guard.is_ok(), "the lock is still held");
}

fn staging_left(data: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(data.join("indexes")) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".staging"))
        .collect()
}

#[test]
fn index_a_file_then_again_unchanged_without_touching_the_index() {
    let f = fresh();
    let found = results(&f.data, &["--index", s(&f.mbox)]);
    assert_eq!(found.len(), 1, "{found:?}");
    let first = &found[0];
    assert_eq!(first["input"], s(&f.mbox));
    assert_eq!(first["action"], "indexed");
    assert_eq!(first["messages"], 30);
    assert_eq!(first["mailbox"]["status"], "ready");
    assert_eq!(first["mailbox"]["message_count"], 30);
    assert_eq!(first["mailbox"]["name"], "inbox");
    assert!(first.get("error").is_none());
    released(&f.data);

    let id = first["mailbox"]["id"].as_str().expect("id").to_string();
    let index = f.data.join("indexes").join(&id);
    let before = snapshot(&index);
    let again = results(&f.data, &["--index", s(&f.mbox)]);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0]["action"], "unchanged");
    assert_eq!(again[0]["mailbox"]["id"], id.as_str());
    assert_eq!(snapshot(&index), before);

    // Text: the table and the closing sentence.
    let output = run(&f.data, &["--index", s(&f.mbox)]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("header").split_whitespace().collect();
    assert_eq!(
        header,
        ["ACTION", "NAME", "STATUS", "MESSAGES", "ERRORS", "PATH"]
    );
    let row = lines.next().expect("row");
    assert!(row.starts_with("unchanged"), "{row}");
    assert!(row.contains("inbox") && row.contains("ready") && row.contains("30"));
    assert!(text.trim_end().ends_with('.'), "{text}");
    assert!(text.contains("1 mailbox unchanged (30 messages)"), "{text}");
    released(&f.data);
}

#[test]
fn two_message_files_make_one_mailbox() {
    let f = fresh();
    let dir = f.tmp.path().join("messages");
    std::fs::create_dir(&dir).expect("dir");
    let a = dir.join("simple.eml");
    let b = dir.join("crlf-bom.eml");
    std::fs::copy(fixture("tests/fixtures/eml/simple.eml"), &a).expect("copy");
    std::fs::copy(fixture("tests/fixtures/eml/crlf-bom.eml"), &b).expect("copy");
    let found = results(&f.data, &["--index", s(&a), s(&b)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["action"], "indexed");
    assert_eq!(found[0]["input"], s(&a));
    assert_eq!(found[0]["mailbox"]["kind"], "folder");
    assert_eq!(found[0]["messages"], 2);
    released(&f.data);
}

#[test]
fn a_zip_opens_every_mailbox_entry_or_the_one_named_by_entry() {
    let f = fresh();
    let zip = f.tmp.path().join("takeout.zip");
    std::fs::copy(
        fixture("tests/fixtures/archives/takeout-two-mailboxes.zip"),
        &zip,
    )
    .expect("copy");
    let found = results(&f.data, &["--index", s(&zip)]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|r| r["action"] == "indexed"));
    assert!(found.iter().all(|r| r["input"] == s(&zip)));
    assert!(found.iter().all(|r| r["mailbox"]["kind"] == "archive_zip"));

    let other = f.tmp.path().join("other-data");
    let one = results(
        &other,
        &["--index", s(&zip), "--entry", "Takeout/Mail/Work.mbox"],
    );
    assert_eq!(one.len(), 1, "{one:?}");
    assert_eq!(one[0]["action"], "indexed");
    assert_eq!(one[0]["mailbox"]["status"], "ready");
    released(&other);
}

#[test]
fn update_reindexes_a_grown_file_and_reports_a_deleted_one_missing() {
    let f = fresh();
    let first = results(&f.data, &["--index", s(&f.mbox)]);
    let id = first[0]["mailbox"]["id"].as_str().expect("id").to_string();

    // One more message at the end of the file.
    let extra = f.tmp.path().join("extra.mbox");
    generated_mbox(&extra, 1);
    let mut bytes = std::fs::read(&f.mbox).expect("read");
    if !bytes.ends_with(b"\n\n") {
        bytes.extend_from_slice(b"\n");
    }
    bytes.extend_from_slice(&std::fs::read(&extra).expect("read extra"));
    std::fs::write(&f.mbox, bytes).expect("append");

    let updated = results(&f.data, &["--update"]);
    assert_eq!(updated.len(), 1, "{updated:?}");
    assert_eq!(updated[0]["action"], "reindexed");
    assert_eq!(updated[0]["input"], id.as_str());
    assert_eq!(updated[0]["messages"], 31);
    assert_eq!(updated[0]["mailbox"]["message_count"], 31);

    let unchanged = results(&f.data, &["--update", &id]);
    assert_eq!(unchanged[0]["action"], "unchanged");

    std::fs::remove_file(&f.mbox).expect("delete");
    let (code, value, err) = json(&f.data, &["--update", "inbox"]);
    assert_eq!(code, 6, "{err}");
    let missing = &value["results"][0];
    assert_eq!(missing["action"], "missing");
    assert_eq!(missing["input"], "inbox");
    assert_eq!(missing["status_reason"], "missing");
    assert_eq!(missing["error"]["code"], "missing");
    assert!(err.contains("inbox: missing: "), "{err}");
    released(&f.data);
}

#[test]
fn reindex_rebuilds_the_index() {
    let env = env();
    let meta = env
        .data
        .join("indexes")
        .join(&env.id)
        .join("mailbox-meta.json");
    let before = std::fs::metadata(&meta)
        .expect("meta")
        .modified()
        .expect("mtime");
    let registry: Value =
        serde_json::from_slice(&std::fs::read(env.data.join("mailboxes.json")).expect("read"))
            .expect("registry");
    let indexed_at = |registry: &Value| {
        registry
            .as_array()
            .expect("list")
            .iter()
            .find(|m| m["id"] == env.id.as_str())
            .and_then(|m| m["indexed_at"].as_i64())
            .expect("indexed_at")
    };
    let old = indexed_at(&registry);

    let found = results(&env.data, &["--reindex", &env.id]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["action"], "reindexed");
    assert_eq!(found[0]["messages"], 30);
    let after = std::fs::metadata(&meta)
        .expect("meta")
        .modified()
        .expect("mtime");
    assert!(after > before, "the index was not rebuilt");
    let registry: Value =
        serde_json::from_slice(&std::fs::read(env.data.join("mailboxes.json")).expect("read"))
            .expect("registry");
    assert!(indexed_at(&registry) >= old);
    released(&env.data);
}

#[test]
fn remove_needs_yes_then_sets_the_annotations_aside() {
    let env = env();
    let before = snapshot(&env.data);
    let (code, err) = env.fails(&["--remove", &env.id]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--yes"), "{err}");
    assert!(err.contains("gmail-takeout-sample"), "{err}");
    assert!(err.contains("30 messages"), "{err}");
    assert!(err.contains("tags and folders"), "{err}");
    assert_eq!(snapshot(&env.data), before);

    let found = results(&env.data, &["--remove", &env.id, "--yes"]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["action"], "removed");
    assert_eq!(found[0]["mailbox"]["id"], env.id.as_str());
    assert!(!env.data.join("indexes").join(&env.id).exists());
    let removed: Vec<String> = std::fs::read_dir(env.data.join("annotations/removed"))
        .expect("annotations set aside")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        removed.iter().any(|n| n.starts_with(&env.id)),
        "{removed:?}"
    );
    let list = env.json(&["--list-mailboxes"]);
    assert_eq!(list["mailboxes"].as_array().map(Vec::len), Some(1));
    released(&env.data);
}

#[test]
fn an_unknown_mailbox_starts_nothing() {
    let env = env();
    let before = snapshot(&env.data);
    for args in [
        &["--update", "nothing-like-this"][..],
        &["--reindex", "nothing-like-this"],
        &["--remove", "nothing-like-this", "--yes"],
        &["--embed", "nothing-like-this"],
    ] {
        let (code, err) = env.fails(args);
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains("nothing-like-this"), "{err}");
    }
    assert_eq!(snapshot(&env.data), before);
}

#[test]
fn a_path_that_does_not_exist_fails_while_the_other_one_is_indexed() {
    let f = fresh();
    let absent = f.tmp.path().join("absent.mbox");
    let (code, value, err) = json(&f.data, &["--index", s(&absent), s(&f.mbox)]);
    assert_eq!(code, 6, "{err}");
    let found = value["results"].as_array().expect("results");
    assert_eq!(found.len(), 2, "{found:?}");
    let failed = found
        .iter()
        .find(|r| r["input"] == s(&absent))
        .expect("failed entry");
    assert_eq!(failed["action"], "failed");
    assert!(failed["mailbox"].is_null());
    assert!(failed["error"]["code"].is_string());
    assert!(failed["error"]["message"].is_string());
    let indexed = found
        .iter()
        .find(|r| r["input"] == s(&f.mbox))
        .expect("indexed entry");
    assert_eq!(indexed["action"], "indexed");
    assert!(err.contains(&format!("{}: ", s(&absent))), "{err}");
    released(&f.data);
}

#[test]
fn embed_without_the_model_is_refused() {
    let env = env();
    let (code, err) = env.fails(&["--embed"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("model_not_installed"), "{err}");
    released(&env.data);
}

#[test]
fn every_command_is_refused_while_the_app_holds_the_data_folder() {
    let env = env();
    let guard = hold_lock(&env.data, OwnerKind::App);
    let before = snapshot(&env.data);
    let mbox = s(&env.mbox).to_string();
    for args in [
        vec!["--index", mbox.as_str()],
        vec!["--update"],
        vec!["--reindex", env.id.as_str()],
        vec!["--remove", env.id.as_str(), "--yes"],
        vec!["--embed"],
    ] {
        let (code, err) = env.fails(&args);
        assert_eq!(code, 5, "{args:?}: {err}");
        assert!(err.contains("Mbox Viewer (process"), "{args:?}: {err}");
        assert_eq!(snapshot(&env.data), before, "{args:?}");
    }
    let (_, err) = env.fails(&["--index", mbox.as_str()]);
    assert!(
        err.contains("To open the file in the running app instead"),
        "{err}"
    );
    drop(guard);
}

#[test]
fn wait_starts_once_the_app_releases_the_data_folder() {
    let env = env();
    let guard = hold_lock(&env.data, OwnerKind::App);
    let mut child = spawn(&env.data, &["--update", "--wait", "30s", "--json"]);
    let mut err = BufReader::new(child.stderr.take().expect("stderr"));
    let mut line = String::new();
    loop {
        line.clear();
        let read = err.read_line(&mut line).expect("read stderr");
        assert!(read > 0, "the command ended without waiting");
        if line.contains("waiting for") {
            break;
        }
    }
    assert!(line.contains("Mbox Viewer (process"), "{line}");
    drop(guard);
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut err, &mut rest).expect("stderr");
    let output = child.wait_with_output().expect("wait");
    assert_eq!(output.status.code(), Some(0), "{rest}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let found = value["results"].as_array().expect("results");
    assert_eq!(found.len(), 2);
    assert!(
        found.iter().all(|r| r["action"] == "unchanged"),
        "{found:?}"
    );
    released(&env.data);
}

#[cfg(unix)]
#[test]
fn an_interrupt_cancels_the_indexing_cleanly() {
    let f = fresh();
    let big = f.tmp.path().join("big.mbox");
    generated_mbox(&big, 20_000);
    let mut child = spawn(&f.data, &["--index", s(&big), "--progress", "json"]);
    let mut err = BufReader::new(child.stderr.take().expect("stderr"));
    let mut line = String::new();
    loop {
        line.clear();
        let read = err.read_line(&mut line).expect("read stderr");
        assert!(read > 0, "the command ended before any progress");
        if line.contains("\"indexing-progress\"") {
            break;
        }
    }
    let pid = libc::pid_t::try_from(child.id()).expect("pid");
    // SAFETY: sends SIGINT to the child process started above, which is still running (its
    // stderr is open).
    let sent = unsafe { libc::kill(pid, libc::SIGINT) };
    assert_eq!(sent, 0, "kill");
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut err, &mut rest).expect("stderr");
    let output = child.wait_with_output().expect("wait");
    assert_eq!(output.status.code(), Some(130), "{rest}");
    assert!(output.stdout.is_empty());
    assert!(rest.contains("interrupted: "), "{rest}");
    let line = rest
        .lines()
        .find(|l| l.contains("interrupted: "))
        .expect("interrupted line");
    assert!(line.contains("indexing of \"big\" was cancelled"), "{line}");
    let list = command(&f.data, &["--list-mailboxes", "--json"])
        .output()
        .expect("list");
    let list: Value = serde_json::from_slice(&list.stdout).expect("JSON");
    assert_ne!(list["mailboxes"][0]["status"], "ready", "{list}");
    assert!(
        staging_left(&f.data).is_empty(),
        "{:?}",
        staging_left(&f.data)
    );
    released(&f.data);
}
