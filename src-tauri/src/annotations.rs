//! Annotation layer: virtual folders and tags, persisted next to the index
//! (`app_local_data_dir/annotations/<mailbox_id>.json`). The mbox file is never modified.
//!
//! Specification: `docs/superpowers/specs/2026-12-01-annotations-design.md`.
//! The DTOs below are the contract with the frontend (`src/api/types.ts`). The internal
//! structure of the store (loading, key → id resolution, atomic writing) is free.
//!
//! Cross-process protocol (v0.4, the app and the MCP server may write the same file): every
//! modification runs as a transaction ([`AnnotationStore::transact`]) that takes the advisory
//! lock `<id>.json.lock` ([`lock_file`], never deleted), rereads the file and compares its
//! BLAKE3 hash with the one recorded at the last load or write (size and whole-second mtime are
//! not enough), reparses it if it changed, runs the optional pre-write check
//! ([`AnnotationStore::set_write_check`], used by the MCP server to recheck its policy and the
//! registry), applies the change, writes atomically and records the new hash. Reads call
//! [`AnnotationStore::refresh`], which reloads the file when its size or full-precision mtime
//! changed (staleness is acceptable there).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};
use crate::index::MessageSummary;
use crate::mbox::ParsedMessage;
use crate::messages::{ErrorCode, WarningCode};
use crate::query::{AnnotationOperator, Node, Warning, push_warning, rename_annotation_term};
use crate::state::write_atomic;

/// Number of colours of the palette (index `0..16`), identical to `TAG_COLORS` on the TS side.
pub const TAG_COLOR_COUNT: u8 = 16;
/// Maximum length of a tag or folder name (in characters).
pub const MAX_NAME_LEN: usize = 60;
/// Cap of the ids added by `add_search_to_folder`.
pub const FOLDER_ADD_CAP: usize = 500_000;
/// Format version of the annotation file.
pub const ANNOTATIONS_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagInfo {
    pub id: String,
    pub name: String,
    /// Index in the palette (`0..TAG_COLOR_COUNT`).
    pub color: u8,
    /// Number of messages carrying this tag in the mailbox.
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderInfo {
    pub id: String,
    pub name: String,
    /// Original query if the folder was created from a search.
    pub query: Option<String>,
    pub count: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationsView {
    pub mailbox_id: String,
    /// Sorted by name (case-insensitive).
    pub tags: Vec<TagInfo>,
    /// Sorted by name (case-insensitive).
    pub folders: Vec<FolderInfo>,
}

/// Maximum length (bytes) of a Message-ID used as a key (RFC 5322 line limit): beyond it, the
/// content key `h:` is used (an index term is bounded to ~64 KB).
pub const MAX_MESSAGE_ID_KEY_BYTES: usize = 998;

/// Prefix of the keys derived from the Message-ID.
pub const MESSAGE_ID_KEY_PREFIX: &str = "mid:";
/// Prefix of the keys derived from the content (message without a usable Message-ID).
pub const CONTENT_KEY_PREFIX: &str = "h:";
/// Prefix of the position keys `seq:<id>` written by v0.2.0 (migrated to `h:`).
pub const LEGACY_POSITION_KEY_PREFIX: &str = "seq:";
/// Prefix given to a `seq:` key that could not be migrated without the risk of attributing it
/// to another message (file modified since): kept in the file, never resolved.
pub const ORPHAN_KEY_PREFIX: &str = "orphan:";

/// Stable key of a message: `mid:<message_id in ASCII lowercase>` if present (≤
/// [`MAX_MESSAGE_ID_KEY_BYTES`] bytes), otherwise [`content_key`]. Never depends on the
/// position of the message in the file (ANN-R1): adding at the top, deleting or compacting
/// does not move the annotations onto another message.
pub fn message_key(parsed: &ParsedMessage) -> String {
    match parsed
        .message_id
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.len() <= MAX_MESSAGE_ID_KEY_BYTES)
    {
        Some(mid) => format!("{MESSAGE_ID_KEY_PREFIX}{}", mid.to_ascii_lowercase()),
        None => content_key(parsed),
    }
}

/// `h:<32 hex>` key: BLAKE3 fingerprint of the decoded content, which does not change when the
/// file is reordered, compacted or when its status headers are rewritten (`X-Mozilla-Status`,
/// `Status`, `From ` envelope, labels): raw `Date` header, subject, senders and recipients
/// (`From`, `To`, `Cc`), text and HTML body (without `\r`: line endings do not matter), name,
/// type and size of the attachments. Two messages with identical content share their key,
/// hence their annotations (like duplicated Message-IDs).
pub fn content_key(parsed: &ParsedMessage) -> String {
    let mut hasher = blake3::Hasher::new();
    let mut field = |tag: u8, bytes: &[u8]| {
        hasher.update(&[tag]);
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };
    field(
        b'd',
        parsed
            .date_raw
            .as_deref()
            .unwrap_or_default()
            .trim()
            .as_bytes(),
    );
    field(
        b's',
        parsed.subject.as_deref().unwrap_or_default().as_bytes(),
    );
    for (tag, list) in [(b'f', &parsed.from), (b't', &parsed.to), (b'c', &parsed.cc)] {
        for address in list {
            field(tag, address.name.as_deref().unwrap_or_default().as_bytes());
            field(
                tag,
                address.address.as_deref().unwrap_or_default().as_bytes(),
            );
        }
    }
    for (tag, body) in [(b'x', &parsed.text_body), (b'h', &parsed.html_body)] {
        let body = body.as_deref().unwrap_or_default();
        let stripped: Vec<u8> = body.bytes().filter(|b| *b != b'\r').collect();
        field(tag, &stripped);
    }
    for attachment in &parsed.attachments {
        field(
            b'a',
            attachment
                .filename
                .as_deref()
                .unwrap_or_default()
                .as_bytes(),
        );
        field(b'm', attachment.mime_type.as_bytes());
        field(b'z', &attachment.size.to_le_bytes());
    }
    let hex = hasher.finalize().to_hex();
    format!(
        "{CONTENT_KEY_PREFIX}{}",
        hex.as_str().get(..32).unwrap_or(hex.as_str())
    )
}

// ---------------------------------------------------------------------------------------------
// Persistent file

/// Subdirectory of `app_local_data_dir` containing one `<mailbox_id>.json` file per mailbox.
pub const ANNOTATIONS_DIR: &str = "annotations";
/// Subdirectory of [`ANNOTATIONS_DIR`] where `remove_mailbox` sets aside the file of a removed
/// mailbox (`<mailbox_id>.<size>.<mtime>.json`, signature of the mbox file at removal); taken
/// back if a file with the same signature is reopened (ANN-R2).
pub const REMOVED_ANNOTATIONS_DIR: &str = "removed";

/// Persisted tag (file order = creation order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTag {
    pub id: String,
    pub name: String,
    pub color: u8,
    #[serde(default)]
    pub created_at: i64,
}

/// Persisted virtual folder (file order = creation order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub created_at: i64,
}

/// Annotations of a message key (ids sorted by creation order of the tags / folders).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessageRefs {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
}

impl MessageRefs {
    fn is_empty(&self) -> bool {
        self.tags.is_empty() && self.folders.is_empty()
    }
}

/// Content of `annotations/<mailbox_id>.json` (spec §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationsFile {
    pub version: u32,
    #[serde(default)]
    pub tags: Vec<StoredTag>,
    #[serde(default)]
    pub folders: Vec<StoredFolder>,
    /// Message key ([`message_key`]) → annotations.
    #[serde(default)]
    pub messages: BTreeMap<String, MessageRefs>,
}

impl Default for AnnotationsFile {
    fn default() -> Self {
        AnnotationsFile {
            version: ANNOTATIONS_FORMAT_VERSION,
            tags: Vec::new(),
            folders: Vec::new(),
            messages: BTreeMap::new(),
        }
    }
}

impl AnnotationsFile {
    /// Makes a file read from disk consistent (edited by hand, earlier version…): duplicated or
    /// empty tag/folder ids removed, colour outside the palette brought back to 0, references
    /// to non-existent tags/folders removed, references sorted by creation order.
    fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.tags
            .retain(|t| !t.id.is_empty() && seen.insert(t.id.clone()));
        for tag in &mut self.tags {
            if tag.color >= TAG_COLOR_COUNT {
                tag.color = 0;
            }
        }
        let mut seen = HashSet::new();
        self.folders
            .retain(|f| !f.id.is_empty() && seen.insert(f.id.clone()));
        let tag_rank = rank_of(self.tags.iter().map(|t| t.id.as_str()));
        let folder_rank = rank_of(self.folders.iter().map(|f| f.id.as_str()));
        for refs in self.messages.values_mut() {
            normalize_refs(&mut refs.tags, &tag_rank);
            normalize_refs(&mut refs.folders, &folder_rank);
        }
        self.messages.retain(|_, refs| !refs.is_empty());
    }
}

/// Position of each id in the creation order.
fn rank_of<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    ids.enumerate().map(|(i, id)| (id.to_string(), i)).collect()
}

/// Keeps the known ids, without duplicates, sorted according to `rank`.
fn normalize_refs(ids: &mut Vec<String>, rank: &HashMap<String, usize>) {
    ids.retain(|id| rank.contains_key(id));
    ids.sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
    ids.dedup();
}

/// Validated (trimmed) name: not empty, ≤ [`MAX_NAME_LEN`] characters, without control
/// characters or quotation marks (a name must be writable as `tag:"…"` / `folder:"…"` in a query).
pub fn validate_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::coded(ErrorCode::NameEmpty, []));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(AppError::coded(
            ErrorCode::NameTooLong,
            [("max", MAX_NAME_LEN.to_string())],
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(AppError::coded(ErrorCode::NameControlChars, []));
    }
    if name
        .chars()
        .any(|c| matches!(c, '"' | '“' | '”' | '«' | '»' | '„'))
    {
        return Err(AppError::coded(ErrorCode::NameQuotes, []));
    }
    Ok(name.to_string())
}

fn validate_color(color: u8) -> Result<u8> {
    if color < TAG_COLOR_COUNT {
        Ok(color)
    } else {
        Err(AppError::coded(
            ErrorCode::InvalidColor,
            [
                ("color", color.to_string()),
                ("max", (TAG_COLOR_COUNT - 1).to_string()),
            ],
        ))
    }
}

/// `tag_not_found` error.
pub fn tag_not_found(tag_id: &str) -> AppError {
    AppError::coded(ErrorCode::TagNotFound, [("id", tag_id.to_string())])
}

/// `folder_not_found` error.
pub fn folder_not_found(folder_id: &str) -> AppError {
    AppError::coded(ErrorCode::FolderNotFound, [("id", folder_id.to_string())])
}

/// Comparison form of the names (case-insensitive uniqueness and lookup).
fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Short random identifier `<prefix>_xxxxxx` (6 hex; 16 after repeated collisions) absent
/// from `taken`.
fn new_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut attempt = 0usize;
    loop {
        let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut hasher = blake3::Hasher::new();
        hasher.update(&counter.to_le_bytes());
        hasher.update(&nanos.to_le_bytes());
        hasher.update(&std::process::id().to_le_bytes());
        let hex = hasher.finalize().to_hex();
        let len = if attempt < 32 { 6 } else { 16 };
        let id = format!(
            "{prefix}_{}",
            hex.as_str().get(..len).unwrap_or(hex.as_str())
        );
        if !taken(&id) {
            return id;
        }
        attempt += 1;
    }
}

/// Key ↔ ids mapping for the current index (only the annotated keys).
#[derive(Debug, Default)]
struct Resolution {
    key_ids: HashMap<String, Vec<u64>>,
    id_key: HashMap<u64, String>,
}

impl Resolution {
    /// Adds the `(id, key)` pairs retained by `keep`. Linear (SEC2-3): the ids are pushed, then
    /// each touched list is sorted and deduplicated only once, even if hundreds of thousands of
    /// messages share a key (duplicated Message-ID).
    fn extend(&mut self, pairs: Vec<(u64, String)>, keep: impl Fn(&str) -> bool) {
        let mut touched: HashSet<String> = HashSet::new();
        for (id, key) in pairs {
            if !keep(&key) {
                continue;
            }
            self.key_ids.entry(key.clone()).or_default().push(id);
            if !touched.contains(&key) {
                touched.insert(key.clone());
            }
            self.id_key.insert(id, key);
        }
        for key in touched {
            if let Some(ids) = self.key_ids.get_mut(&key) {
                ids.sort_unstable();
                ids.dedup();
            }
        }
    }

    fn remove_key(&mut self, key: &str) {
        if let Some(ids) = self.key_ids.remove(key) {
            for id in ids {
                self.id_key.remove(&id);
            }
        }
    }
}

/// Suffix of the advisory lock file of an annotation file (`<id>.json.lock`).
pub const LOCK_SUFFIX: &str = ".lock";

/// Takes the exclusive advisory lock of the annotation file `path` (`<path>.lock`, created with
/// its directory if needed, never deleted), blocking until it is free. Released when the returned
/// file is dropped (end of the process included).
pub fn lock_file(path: &Path) -> Result<std::fs::File> {
    let mut name = path
        .file_name()
        .ok_or_else(|| AppError::Other(format!("invalid path: {}", path.display())))?
        .to_os_string();
    name.push(LOCK_SUFFIX);
    let lock_path = path.with_file_name(name);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)?;
    file.lock()?;
    Ok(file)
}

/// Content of the annotation file at the last load, write or refresh.
#[derive(Debug, Clone, Default, PartialEq)]
struct DiskState {
    /// BLAKE3 of the bytes last read or written; `None` = no file.
    hash: Option<blake3::Hash>,
    /// Size and full-precision mtime seen at that moment (cheap change detection of the reads).
    sig: Option<(u64, Option<SystemTime>)>,
}

/// Size and modification time of `path`, `None` if it does not exist or cannot be read.
fn file_sig(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::metadata(path)
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}

/// Parses and repairs the bytes of an annotation file; `Err(reason)` if it is corrupt or of an
/// unknown version.
fn parse_file(bytes: &[u8]) -> std::result::Result<AnnotationsFile, String> {
    match serde_json::from_slice::<AnnotationsFile>(bytes) {
        Ok(mut file) if file.version == ANNOTATIONS_FORMAT_VERSION => {
            file.sanitize();
            Ok(file)
        }
        Ok(file) => Err(format!("version {} not supported", file.version)),
        Err(e) => Err(e.to_string()),
    }
}

/// Check run inside every write transaction, while the file lock is held (see the module doc).
pub struct WriteCheck(Box<dyn Fn() -> Result<()> + Send + Sync>);

impl WriteCheck {
    pub fn new(check: impl Fn() -> Result<()> + Send + Sync + 'static) -> Self {
        WriteCheck(Box::new(check))
    }
}

impl std::fmt::Debug for WriteCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WriteCheck")
    }
}

/// Annotations of a mailbox: persistent file + resolution of the keys into ids for the current
/// index. Every modification is written (atomically) before being applied in memory: a failed
/// write leaves the store unchanged.
#[derive(Debug)]
pub struct AnnotationStore {
    path: PathBuf,
    data: AnnotationsFile,
    resolution: Option<Resolution>,
    /// The file could not be read (other than "missing" or "corrupt"), or (read-only mode) it is
    /// corrupt: modifications are refused so as never to overwrite a file that could not be read.
    load_error: Option<String>,
    /// What the store last saw on disk (cross-process change detection).
    disk: DiskState,
    /// A write transaction is running (the mutators called inside it do not relock).
    in_transaction: bool,
    /// Optional check run under the lock before every write.
    write_check: Option<WriteCheck>,
}

impl AnnotationStore {
    /// Path of the annotation file of a mailbox.
    pub fn path_for(data_dir: &Path, mailbox_id: &str) -> PathBuf {
        data_dir
            .join(ANNOTATIONS_DIR)
            .join(format!("{mailbox_id}.json"))
    }

    /// Loads the file (missing → empty store; unreadable or of an unknown version → renamed
    /// `<file>.bak-<timestamp>` under the file lock, empty store, warning logged).
    pub fn load(path: PathBuf) -> Self {
        Self::load_with(path, false)
    }

    /// Loads the file without any side effect (MCP server): missing → empty store and no file is
    /// created; corrupt, unknown version or unreadable → empty store marked unavailable
    /// ([`AnnotationStore::is_unavailable`]), the file is never renamed and modifications are
    /// refused. Legacy `seq:` keys stay as they are (never migrated by this store's owner).
    pub fn load_read_only(path: PathBuf) -> Self {
        Self::load_with(path, true)
    }

    fn load_with(path: PathBuf, read_only: bool) -> Self {
        let mut store = AnnotationStore {
            path,
            data: AnnotationsFile::default(),
            resolution: None,
            load_error: None,
            disk: DiskState::default(),
            in_transaction: false,
            write_check: None,
        };
        match std::fs::read(&store.path) {
            Ok(bytes) => match parse_file(&bytes) {
                Ok(file) => {
                    store.data = file;
                    store.disk = DiskState {
                        hash: Some(blake3::hash(&bytes)),
                        sig: file_sig(&store.path),
                    };
                }
                Err(reason) if read_only => {
                    log::warn!(
                        "{} unreadable ({reason}): tags and folders unavailable",
                        store.path.display()
                    );
                    store.load_error = Some(reason);
                }
                Err(reason) => store.set_aside(&reason),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                log::error!("cannot read {}: {e}", store.path.display());
                store.load_error = Some(e.to_string());
            }
        }
        store
    }

    /// Sets an unusable file aside (`.bak-<timestamp>`), under the file lock: if another process
    /// rewrote it meanwhile with valid content, that content is adopted instead.
    fn set_aside(&mut self, reason: &str) {
        let _lock = lock_file(&self.path)
            .inspect_err(|e| log::warn!("cannot lock {}: {e}", self.path.display()))
            .ok();
        if let Ok(bytes) = std::fs::read(&self.path)
            && let Ok(file) = parse_file(&bytes)
        {
            self.data = file;
            self.disk = DiskState {
                hash: Some(blake3::hash(&bytes)),
                sig: file_sig(&self.path),
            };
            return;
        }
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S");
        let mut backup = self.path.with_file_name(format!("{name}.bak-{stamp}"));
        let mut n = 1;
        while backup.exists() {
            backup = self.path.with_file_name(format!("{name}.bak-{stamp}-{n}"));
            n += 1;
        }
        match std::fs::rename(&self.path, &backup) {
            Ok(()) => log::warn!(
                "{} unreadable ({reason}): saved as {}, annotations reset",
                self.path.display(),
                backup.display()
            ),
            Err(e) => log::error!(
                "{} unreadable ({reason}) and cannot be saved ({e}): annotations reset",
                self.path.display()
            ),
        }
        self.disk = DiskState::default();
    }

    /// `true` if the file could not be read or (read-only mode) is corrupt: no tags or folders are
    /// known and modifications are refused.
    pub fn is_unavailable(&self) -> bool {
        self.load_error.is_some()
    }

    /// Installs (or removes) the check run under the file lock before every write.
    pub fn set_write_check(&mut self, check: Option<WriteCheck>) {
        self.write_check = check;
    }

    /// Reloads the file if another process changed it (size or full-precision mtime differ, then
    /// content hash differs). Returns `true` if the content changed (the resolution is then
    /// forgotten and must be rebuilt). A file that became corrupt is not loaded (the current
    /// content stays in memory; writes are refused until it is repaired).
    pub fn refresh(&mut self) -> bool {
        let sig = file_sig(&self.path);
        if sig == self.disk.sig && (sig.is_some() || self.disk.hash.is_none()) {
            return false;
        }
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let hash = blake3::hash(&bytes);
                if Some(hash) == self.disk.hash {
                    self.disk.sig = sig;
                    return false;
                }
                match parse_file(&bytes) {
                    Ok(file) => {
                        self.data = file;
                        self.disk = DiskState {
                            hash: Some(hash),
                            sig,
                        };
                        self.resolution = None;
                        true
                    }
                    Err(reason) => {
                        log::warn!(
                            "{} changed but is unreadable ({reason}): previous annotations kept",
                            self.path.display()
                        );
                        // Hash kept: the next write transaction sees the change and refuses.
                        self.disk.sig = sig;
                        false
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if self.disk.hash.is_none() {
                    return false;
                }
                self.data = AnnotationsFile::default();
                self.disk = DiskState::default();
                self.resolution = None;
                true
            }
            Err(e) => {
                log::warn!("cannot reread {}: {e}", self.path.display());
                false
            }
        }
    }

    /// Runs `f` as one write transaction (see the module doc): file lock, reload of a file
    /// changed by another process, pre-write check, then `f` (whose writes record the new
    /// content hash). Nested calls (the mutators inside `f`) reuse the transaction.
    pub fn transact<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.in_transaction {
            return f(self);
        }
        self.refuse_if_unreadable()?;
        let _lock = lock_file(&self.path)?;
        self.in_transaction = true;
        let result = self.locked_transaction(f);
        self.in_transaction = false;
        result
    }

    fn locked_transaction<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.reload_locked()?;
        if let Some(check) = &self.write_check {
            (check.0)()?;
        }
        f(self)
    }

    /// With the lock held: rereads the file and adopts it if its hash differs from the recorded
    /// one. A corrupt file is never overwritten (error).
    fn reload_locked(&mut self) -> Result<()> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let hash = bytes.as_deref().map(blake3::hash);
        if hash == self.disk.hash {
            return Ok(());
        }
        self.data = match bytes {
            None => AnnotationsFile::default(),
            Some(bytes) => parse_file(&bytes).map_err(|reason| {
                AppError::Other(format!(
                    "annotations changed on disk and unreadable ({reason}): modification refused \
                     so as not to overwrite {}",
                    self.path.display()
                ))
            })?,
        };
        self.disk = DiskState {
            hash,
            sig: file_sig(&self.path),
        };
        self.resolution = None;
        Ok(())
    }

    fn refuse_if_unreadable(&self) -> Result<()> {
        match &self.load_error {
            Some(e) => Err(AppError::Other(format!(
                "annotations unreadable ({e}): modification refused so as not to overwrite {}",
                self.path.display()
            ))),
            None => Ok(()),
        }
    }

    /// Tag designated by `reference`: exact id first, then case-insensitive name.
    pub fn tag_by_ref(&self, reference: &str) -> Option<&StoredTag> {
        self.data
            .tags
            .iter()
            .find(|t| t.id == reference)
            .or_else(|| self.tag_by_name(reference))
    }

    /// Folder designated by `reference`: exact id first, then case-insensitive name.
    pub fn folder_by_ref(&self, reference: &str) -> Option<&StoredFolder> {
        self.data
            .folders
            .iter()
            .find(|f| f.id == reference)
            .or_else(|| self.folder_by_name(reference))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn data(&self) -> &AnnotationsFile {
        &self.data
    }

    /// Deletes the file (missing: no error), under the file lock.
    pub fn delete_file(&mut self) -> Result<()> {
        let _lock = lock_file(&self.path)?;
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.disk = DiskState::default();
        Ok(())
    }

    // ------------------------------------------------------------ resolution

    /// Annotated keys (to be resolved into ids with the index).
    pub fn annotated_keys(&self) -> Vec<String> {
        self.data.messages.keys().cloned().collect()
    }

    /// Annotated keys carrying a tag or folder named by a `tag:` / `folder:` term of `root`
    /// (to be resolved before [`AnnotationStore::resolve_query`] without resolving every key).
    pub fn keys_for_query(&self, root: &Node) -> Vec<String> {
        let mut tags: HashSet<&str> = HashSet::new();
        let mut folders: HashSet<&str> = HashSet::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            match node {
                Node::And(children) | Node::Or(children) => stack.extend(children),
                Node::Not(inner) => stack.push(inner),
                Node::Tag(name) => tags.extend(self.tag_by_name(name).map(|t| t.id.as_str())),
                Node::Folder(name) => {
                    folders.extend(self.folder_by_name(name).map(|f| f.id.as_str()));
                }
                _ => {}
            }
        }
        if tags.is_empty() && folders.is_empty() {
            return Vec::new();
        }
        self.data
            .messages
            .iter()
            .filter(|(_, refs)| {
                refs.tags.iter().any(|t| tags.contains(t.as_str()))
                    || refs.folders.iter().any(|f| folders.contains(f.as_str()))
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Position keys inherited from v0.2.0 (`seq:<id>`) and their `id`, to be migrated.
    pub fn legacy_position_keys(&self) -> Vec<(String, u64)> {
        self.data
            .messages
            .keys()
            .filter_map(|key| {
                let id = key.strip_prefix(LEGACY_POSITION_KEY_PREFIX)?.parse().ok()?;
                Some((key.clone(), id))
            })
            .collect()
    }

    /// Last modification date of the file (Unix seconds), if it exists.
    pub fn file_mtime(&self) -> Option<i64> {
        crate::state::file_signature(&self.path)
            .ok()
            .map(|(_, mtime)| mtime)
    }

    /// Renames keys (migration) in a single write; the annotations of a renamed key are merged
    /// with those already present under the target key. The resolution is forgotten (rebuilt on
    /// the next access).
    pub fn rename_keys(&mut self, renames: &[(String, String)]) -> Result<()> {
        self.transact(|store| {
            let mut next = store.data.clone();
            for (from, to) in renames {
                if from == to {
                    continue;
                }
                let Some(refs) = next.messages.remove(from) else {
                    continue;
                };
                let target = next.messages.entry(to.clone()).or_default();
                target.tags.extend(refs.tags);
                target.folders.extend(refs.folders);
            }
            next.sanitize();
            store.commit(next)?;
            store.resolution = None;
            Ok(())
        })
    }

    /// Replaces the resolution with `pairs` (`(id, key)` from the index); keys that are not
    /// annotated are ignored.
    pub fn set_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let mut resolution = Resolution::default();
        resolution.extend(pairs, |key| self.data.messages.contains_key(key));
        self.resolution = Some(resolution);
    }

    /// Adds mappings (newly annotated keys) to the current resolution. No effect without a
    /// resolution (forgotten after a reload: it is rebuilt in full on the next access).
    pub fn extend_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let messages = &self.data.messages;
        if let Some(resolution) = &mut self.resolution {
            resolution.extend(pairs, |key| messages.contains_key(key));
        }
    }

    /// Forgets the resolution (index removed or replaced).
    pub fn clear_resolution(&mut self) {
        self.resolution = None;
    }

    pub fn is_resolved(&self) -> bool {
        self.resolution.is_some()
    }

    /// Resolved ids carrying a key whose annotations satisfy `pred`, sorted.
    fn ids_where(&self, pred: impl Fn(&MessageRefs) -> bool) -> Vec<u64> {
        let Some(resolution) = &self.resolution else {
            return Vec::new();
        };
        let mut out: Vec<u64> = self
            .data
            .messages
            .iter()
            .filter(|(_, refs)| pred(refs))
            .filter_map(|(key, _)| resolution.key_ids.get(key))
            .flatten()
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// (Resolved) ids of the messages carrying the tag `tag_id`.
    pub fn ids_with_tag(&self, tag_id: &str) -> Vec<u64> {
        self.ids_where(|refs| refs.tags.iter().any(|t| t == tag_id))
    }

    /// (Resolved) ids of the messages of the folder `folder_id`.
    pub fn ids_in_folder(&self, folder_id: &str) -> Vec<u64> {
        self.ids_where(|refs| refs.folders.iter().any(|f| f == folder_id))
    }

    pub fn tag_by_name(&self, name: &str) -> Option<&StoredTag> {
        let wanted = name_key(name);
        self.data.tags.iter().find(|t| name_key(&t.name) == wanted)
    }

    pub fn folder_by_name(&self, name: &str) -> Option<&StoredFolder> {
        let wanted = name_key(name);
        self.data
            .folders
            .iter()
            .find(|f| name_key(&f.name) == wanted)
    }

    /// Replaces every `Tag`/`Folder` of the query with the `IdSet` of its messages; an unknown
    /// name gives an empty set and a warning (returned).
    pub fn resolve_query(&self, root: &mut Node) -> Vec<Warning> {
        let mut warnings = Vec::new();
        self.resolve_node(root, &mut warnings);
        warnings
    }

    fn resolve_node(&self, node: &mut Node, warnings: &mut Vec<Warning>) {
        let replacement = match node {
            Node::And(children) | Node::Or(children) => {
                for child in children {
                    self.resolve_node(child, warnings);
                }
                None
            }
            Node::Not(inner) => {
                self.resolve_node(inner, warnings);
                None
            }
            Node::Tag(name) => Some(match self.tag_by_name(name) {
                Some(tag) => self.ids_with_tag(&tag.id),
                None => {
                    push_warning(
                        warnings,
                        Warning::new(WarningCode::UnknownTag, [("name", name.clone())]),
                    );
                    Vec::new()
                }
            }),
            Node::Folder(name) => Some(match self.folder_by_name(name) {
                Some(folder) => self.ids_in_folder(&folder.id),
                None => {
                    push_warning(
                        warnings,
                        Warning::new(WarningCode::UnknownFolder, [("name", name.clone())]),
                    );
                    Vec::new()
                }
            }),
            _ => None,
        };
        if let Some(ids) = replacement {
            *node = Node::IdSet(ids);
        }
    }

    /// Fills in `tag_ids` / `folder_ids` (creation order) of a summary.
    pub fn decorate(&self, summary: &mut MessageSummary) {
        let refs = self
            .resolution
            .as_ref()
            .and_then(|r| r.id_key.get(&summary.id))
            .and_then(|key| self.data.messages.get(key));
        match refs {
            Some(refs) => {
                summary.tag_ids.clone_from(&refs.tags);
                summary.folder_ids.clone_from(&refs.folders);
            }
            None => {
                summary.tag_ids.clear();
                summary.folder_ids.clear();
            }
        }
    }

    /// View sent to the frontend. `count` = resolved messages; without resolution (mailbox not
    /// ready), the number of annotated keys.
    pub fn view(&self, mailbox_id: &str) -> AnnotationsView {
        let mut tag_counts: HashMap<&str, u64> = HashMap::new();
        let mut folder_counts: HashMap<&str, u64> = HashMap::new();
        for (key, refs) in &self.data.messages {
            let n = match &self.resolution {
                Some(r) => r.key_ids.get(key).map_or(0, |ids| ids.len() as u64),
                None => 1,
            };
            if n == 0 {
                continue;
            }
            for tag in &refs.tags {
                *tag_counts.entry(tag.as_str()).or_insert(0) += n;
            }
            for folder in &refs.folders {
                *folder_counts.entry(folder.as_str()).or_insert(0) += n;
            }
        }
        let mut tags: Vec<TagInfo> = self
            .data
            .tags
            .iter()
            .map(|t| TagInfo {
                id: t.id.clone(),
                name: t.name.clone(),
                color: t.color,
                count: tag_counts.get(t.id.as_str()).copied().unwrap_or(0),
            })
            .collect();
        tags.sort_by(|a, b| {
            name_key(&a.name)
                .cmp(&name_key(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut folders: Vec<FolderInfo> = self
            .data
            .folders
            .iter()
            .map(|f| FolderInfo {
                id: f.id.clone(),
                name: f.name.clone(),
                query: f.query.clone(),
                count: folder_counts.get(f.id.as_str()).copied().unwrap_or(0),
                created_at: f.created_at,
            })
            .collect();
        folders.sort_by(|a, b| {
            name_key(&a.name)
                .cmp(&name_key(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        AnnotationsView {
            mailbox_id: mailbox_id.to_string(),
            tags,
            folders,
        }
    }

    // ---------------------------------------------------------- modifications

    /// Writes `next` then adopts it (nothing changes if the write fails).
    fn commit(&mut self, next: AnnotationsFile) -> Result<()> {
        self.disk = self.write_file(&next)?;
        self.data = next;
        Ok(())
    }

    /// Writes `file` atomically, as compact JSON (R4: a file half the size of the indented one,
    /// rewritten on every modification), and returns what is now on disk. Refused if the existing
    /// file could not be read. Called inside a transaction (file lock held).
    fn write_file(&self, file: &AnnotationsFile) -> Result<DiskState> {
        self.refuse_if_unreadable()?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(file)?;
        write_atomic(&self.path, &bytes)?;
        Ok(DiskState {
            hash: Some(blake3::hash(&bytes)),
            sig: file_sig(&self.path),
        })
    }

    /// Modifies the tag and folder lists in place (without touching the messages), writes the
    /// file, and restores the lists if the write fails (no copy of the whole store, R4).
    fn edit_lists(
        &mut self,
        edit: impl FnOnce(&mut Vec<StoredTag>, &mut Vec<StoredFolder>),
    ) -> Result<()> {
        let saved = (self.data.tags.clone(), self.data.folders.clone());
        edit(&mut self.data.tags, &mut self.data.folders);
        match self.write_file(&self.data) {
            Ok(disk) => {
                self.disk = disk;
                Ok(())
            }
            Err(e) => {
                (self.data.tags, self.data.folders) = saved;
                Err(e)
            }
        }
    }

    /// Modifies in place the annotations of the keys `keys` (`edit` receives empty annotations
    /// for a key that is not annotated), writes the file, and returns `(newly annotated keys,
    /// emptied keys)`. Only the modified keys are saved and restored if the write fails: no
    /// copy of the whole store on every click (R4). Nothing is written if nothing changes.
    fn edit_messages(
        &mut self,
        keys: &[String],
        mut edit: impl FnMut(&mut MessageRefs),
    ) -> Result<(Vec<String>, Vec<String>)> {
        let mut saved: Vec<(String, Option<MessageRefs>)> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let (mut added, mut emptied) = (Vec::new(), Vec::new());
        for key in keys {
            if !seen.insert(key.as_str()) {
                continue;
            }
            let before = self.data.messages.get(key).cloned();
            let mut refs = before.clone().unwrap_or_default();
            edit(&mut refs);
            let unchanged = match &before {
                Some(before) => *before == refs,
                None => refs.is_empty(),
            };
            if unchanged {
                continue;
            }
            if refs.is_empty() {
                self.data.messages.remove(key);
                emptied.push(key.clone());
            } else {
                if before.is_none() {
                    added.push(key.clone());
                }
                self.data.messages.insert(key.clone(), refs);
            }
            saved.push((key.clone(), before));
        }
        if saved.is_empty() {
            return Ok((added, emptied));
        }
        match self.write_file(&self.data) {
            Ok(disk) => self.disk = disk,
            Err(e) => {
                for (key, before) in saved {
                    match before {
                        Some(refs) => self.data.messages.insert(key, refs),
                        None => self.data.messages.remove(&key),
                    };
                }
                return Err(e);
            }
        }
        Ok((added, emptied))
    }

    fn tag_index(&self, tag_id: &str) -> Result<usize> {
        self.data
            .tags
            .iter()
            .position(|t| t.id == tag_id)
            .ok_or_else(|| tag_not_found(tag_id))
    }

    fn folder_index(&self, folder_id: &str) -> Result<usize> {
        self.data
            .folders
            .iter()
            .position(|f| f.id == folder_id)
            .ok_or_else(|| folder_not_found(folder_id))
    }

    fn check_unique_tag(&self, name: &str, except: Option<&str>) -> Result<()> {
        let wanted = name_key(name);
        if self
            .data
            .tags
            .iter()
            .any(|t| Some(t.id.as_str()) != except && name_key(&t.name) == wanted)
        {
            return Err(AppError::coded(
                ErrorCode::TagExists,
                [("name", name.to_string())],
            ));
        }
        Ok(())
    }

    fn check_unique_folder(&self, name: &str, except: Option<&str>) -> Result<()> {
        let wanted = name_key(name);
        if self
            .data
            .folders
            .iter()
            .any(|f| Some(f.id.as_str()) != except && name_key(&f.name) == wanted)
        {
            return Err(AppError::coded(
                ErrorCode::FolderExists,
                [("name", name.to_string())],
            ));
        }
        Ok(())
    }

    /// Creates a tag; returns its id.
    pub fn create_tag(&mut self, name: &str, color: u8) -> Result<String> {
        self.transact(|s| s.create_tag_locked(name, color))
    }

    fn create_tag_locked(&mut self, name: &str, color: u8) -> Result<String> {
        let name = validate_name(name)?;
        let color = validate_color(color)?;
        self.check_unique_tag(&name, None)?;
        let id = new_id("t", |id| self.data.tags.iter().any(|t| t.id == id));
        let tag = StoredTag {
            id: id.clone(),
            name,
            color,
            created_at: chrono::Utc::now().timestamp(),
        };
        self.edit_lists(|tags, _| tags.push(tag))?;
        Ok(id)
    }

    /// Renames and/or recolours a tag (`None` = unchanged).
    pub fn update_tag(
        &mut self,
        tag_id: &str,
        name: Option<&str>,
        color: Option<u8>,
    ) -> Result<()> {
        self.transact(|s| s.update_tag_locked(tag_id, name, color))
    }

    fn update_tag_locked(
        &mut self,
        tag_id: &str,
        name: Option<&str>,
        color: Option<u8>,
    ) -> Result<()> {
        let index = self.tag_index(tag_id)?;
        let name = name.map(validate_name).transpose()?;
        let color = color.map(validate_color).transpose()?;
        if let Some(name) = &name {
            self.check_unique_tag(name, Some(tag_id))?;
        }
        self.edit_lists(|tags, folders| {
            if let Some(tag) = tags.get_mut(index) {
                if let Some(name) = name {
                    let old = std::mem::replace(&mut tag.name, name);
                    rename_in_folder_queries(folders, AnnotationOperator::Tag, &old, &tag.name);
                }
                if let Some(color) = color {
                    tag.color = color;
                }
            }
        })
    }

    /// Deletes a tag and removes it from every message.
    pub fn delete_tag(&mut self, tag_id: &str) -> Result<()> {
        self.transact(|s| s.delete_tag_locked(tag_id))
    }

    fn delete_tag_locked(&mut self, tag_id: &str) -> Result<()> {
        let index = self.tag_index(tag_id)?;
        let mut next = self.data.clone();
        next.tags.remove(index);
        for refs in next.messages.values_mut() {
            refs.tags.retain(|t| t != tag_id);
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
        self.forget_keys(&emptied);
        Ok(())
    }

    /// Creates a folder (optional original query); returns its id.
    pub fn create_folder(&mut self, name: &str, query: Option<&str>) -> Result<String> {
        self.transact(|s| s.create_folder_locked(name, query))
    }

    fn create_folder_locked(&mut self, name: &str, query: Option<&str>) -> Result<String> {
        let name = validate_name(name)?;
        self.check_unique_folder(&name, None)?;
        let id = new_id("f", |id| self.data.folders.iter().any(|f| f.id == id));
        let folder = StoredFolder {
            id: id.clone(),
            name,
            query: query
                .map(str::trim)
                .filter(|q| !q.is_empty())
                .map(str::to_string),
            created_at: chrono::Utc::now().timestamp(),
        };
        self.edit_lists(|_, folders| folders.push(folder))?;
        Ok(id)
    }

    pub fn rename_folder(&mut self, folder_id: &str, name: &str) -> Result<()> {
        self.transact(|s| s.rename_folder_locked(folder_id, name))
    }

    fn rename_folder_locked(&mut self, folder_id: &str, name: &str) -> Result<()> {
        let index = self.folder_index(folder_id)?;
        let name = validate_name(name)?;
        self.check_unique_folder(&name, Some(folder_id))?;
        self.edit_lists(|_, folders| {
            if let Some(folder) = folders.get_mut(index) {
                let old = std::mem::replace(&mut folder.name, name.clone());
                rename_in_folder_queries(folders, AnnotationOperator::Folder, &old, &name);
            }
        })
    }

    /// Deletes a folder and removes it from every message.
    pub fn delete_folder(&mut self, folder_id: &str) -> Result<()> {
        self.transact(|s| s.delete_folder_locked(folder_id))
    }

    fn delete_folder_locked(&mut self, folder_id: &str) -> Result<()> {
        let index = self.folder_index(folder_id)?;
        let mut next = self.data.clone();
        next.folders.remove(index);
        for refs in next.messages.values_mut() {
            refs.folders.retain(|f| f != folder_id);
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
        self.forget_keys(&emptied);
        Ok(())
    }

    /// Adds (`add`) then removes (`remove`) tags on the keys `keys`. Unknown tag → error
    /// (nothing is modified). Returns the newly annotated keys (to be resolved).
    pub fn set_tags(
        &mut self,
        keys: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<Vec<String>> {
        self.transact(|s| s.set_tags_locked(keys, add, remove))
    }

    fn set_tags_locked(
        &mut self,
        keys: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<Vec<String>> {
        for tag in add.iter().chain(remove) {
            self.tag_index(tag)?;
        }
        let rank = rank_of(self.data.tags.iter().map(|t| t.id.as_str()));
        let (added, emptied) = self.edit_messages(keys, |refs| {
            refs.tags.extend(add.iter().cloned());
            refs.tags.retain(|t| !remove.contains(t));
            normalize_refs(&mut refs.tags, &rank);
        })?;
        self.forget_keys(&emptied);
        Ok(added)
    }

    /// Adds the keys `keys` to the folder (idempotent). Returns the newly annotated keys.
    pub fn add_to_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<Vec<String>> {
        self.transact(|s| s.add_to_folder_locked(folder_id, keys))
    }

    fn add_to_folder_locked(&mut self, folder_id: &str, keys: &[String]) -> Result<Vec<String>> {
        self.folder_index(folder_id)?;
        let rank = rank_of(self.data.folders.iter().map(|f| f.id.as_str()));
        let (added, _) = self.edit_messages(keys, |refs| {
            if !refs.folders.iter().any(|f| f == folder_id) {
                refs.folders.push(folder_id.to_string());
                normalize_refs(&mut refs.folders, &rank);
            }
        })?;
        Ok(added)
    }

    /// Removes the keys `keys` from the folder (idempotent).
    pub fn remove_from_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<()> {
        self.transact(|s| s.remove_from_folder_locked(folder_id, keys))
    }

    fn remove_from_folder_locked(&mut self, folder_id: &str, keys: &[String]) -> Result<()> {
        self.folder_index(folder_id)?;
        let (_, emptied) = self.edit_messages(keys, |refs| {
            refs.folders.retain(|f| f != folder_id);
        })?;
        self.forget_keys(&emptied);
        Ok(())
    }

    fn forget_keys(&mut self, keys: &[String]) {
        if let Some(resolution) = &mut self.resolution {
            for key in keys {
                resolution.remove_key(key);
            }
        }
    }
}

/// Rewrites, in the stored folder queries, the `tag:`/`folder:` terms that designate `old`
/// (renamed to `new`), so that "Rerun the original search" stays correct.
fn rename_in_folder_queries(
    folders: &mut [StoredFolder],
    operator: AnnotationOperator,
    old: &str,
    new: &str,
) {
    if old == new {
        return;
    }
    for folder in folders {
        if let Some(rewritten) = folder
            .query
            .as_deref()
            .and_then(|query| rename_annotation_term(query, operator, old, new))
        {
            folder.query = Some(rewritten);
        }
    }
}

/// Removes the keys without any annotation left; returns those keys.
fn drop_empty(file: &mut AnnotationsFile) -> Vec<String> {
    let emptied: Vec<String> = file
        .messages
        .iter()
        .filter(|(_, refs)| refs.is_empty())
        .map(|(key, _)| key.clone())
        .collect();
    for key in &emptied {
        file.messages.remove(key);
    }
    emptied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &tempfile::TempDir) -> AnnotationStore {
        AnnotationStore::load(AnnotationStore::path_for(dir.path(), "0123456789abcdef"))
    }

    fn on_disk(store: &AnnotationStore) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(store.path()).expect("read")).expect("json")
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| k.to_string()).collect()
    }

    fn summary(id: u64) -> MessageSummary {
        MessageSummary {
            id,
            message_id: None,
            thread_id: String::new(),
            date: None,
            from: Vec::new(),
            to: Vec::new(),
            cc: Vec::new(),
            subject: String::new(),
            preview: String::new(),
            snippet: None,
            has_attachment: false,
            attachment_count: 0,
            attachment_names: Vec::new(),
            labels: Vec::new(),
            size: 0,
            tag_ids: vec!["stale".into()],
            folder_ids: vec!["stale".into()],
            matched_in: Vec::new(),
            attachment_match: false,
        }
    }

    #[test]
    fn missing_file_gives_an_empty_store_without_writing() {
        let dir = tempfile::tempdir().expect("tmp");
        let s = store(&dir);
        assert_eq!(s.data(), &AnnotationsFile::default());
        assert!(!s.path().exists());
        let view = s.view("0123456789abcdef");
        assert_eq!(view.mailbox_id, "0123456789abcdef");
        assert!(view.tags.is_empty() && view.folders.is_empty());
    }

    #[test]
    fn create_tag_persists_in_the_documented_format() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let id = s.create_tag("  Client Atlas ", 11).expect("create");
        assert!(id.starts_with("t_") && id.len() == 8, "{id}");
        let json = on_disk(&s);
        assert_eq!(json["version"], 1);
        assert_eq!(json["tags"][0]["id"], id.as_str());
        assert_eq!(json["tags"][0]["name"], "Client Atlas");
        assert_eq!(json["tags"][0]["color"], 11);
        assert!(json["tags"][0]["created_at"].as_i64().unwrap_or(0) > 0);
        assert_eq!(json["folders"], serde_json::json!([]));
        assert_eq!(json["messages"], serde_json::json!({}));
        // Reload: identical.
        let again = store(&dir);
        assert_eq!(again.data(), s.data());
        assert_eq!(
            again.path(),
            dir.path().join("annotations/0123456789abcdef.json")
        );
    }

    #[test]
    fn names_are_validated() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        for bad in ["", "   ", "a\"b", "« x »", "tab\there", &"x".repeat(61)] {
            let err = s.create_tag(bad, 0).expect_err(bad);
            assert_eq!(err.kind(), "other");
        }
        assert!(
            s.create_tag(&"é".repeat(60), 0).is_ok(),
            "60 characters (multi-byte)"
        );
        assert!(s.create_folder("", None).is_err());
        assert!(s.create_folder(&"x".repeat(61), None).is_err());
        assert_eq!(s.data().tags.len(), 1);
    }

    #[test]
    fn names_are_unique_case_insensitively_per_kind() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        s.create_tag("Urgent", 0).expect("tag");
        let err = s.create_tag(" URGENT ", 3).expect_err("duplicate");
        assert!(err.to_string().contains("already exists"), "{err}");
        // Same name for a folder: allowed (distinct namespaces).
        let folder = s.create_folder("urgent", None).expect("folder");
        assert!(s.create_folder("Urgent", None).is_err());
        let other = s.create_folder("Other", None).expect("folder");
        assert!(s.rename_folder(&other, "URGENT").is_err());
        s.rename_folder(&folder, "Urgent")
            .expect("same folder, other case");
    }

    /// `(code, params, message)` of an error, as serialised for the frontend.
    fn coded(err: AppError) -> (String, serde_json::Value, String) {
        let json = serde_json::to_value(&err).expect("json");
        assert_eq!(json["kind"], "other", "{json}");
        (
            json["code"].as_str().unwrap_or("<null>").to_string(),
            json["params"].clone(),
            json["message"].as_str().unwrap_or_default().to_string(),
        )
    }

    #[test]
    fn user_facing_errors_carry_their_code_and_params() {
        use serde_json::json;
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        assert_eq!(
            coded(s.create_tag("  ", 0).expect_err("empty")),
            (
                "name_empty".into(),
                json!({}),
                "The name cannot be empty".into()
            )
        );
        assert_eq!(
            coded(s.create_tag(&"x".repeat(61), 0).expect_err("long")),
            (
                "name_too_long".into(),
                json!({ "max": "60" }),
                "The name cannot exceed 60 characters".into()
            )
        );
        assert_eq!(
            coded(s.create_tag("a\u{7}b", 0).expect_err("control")),
            (
                "name_control_chars".into(),
                json!({}),
                "The name cannot contain control characters".into()
            )
        );
        assert_eq!(
            coded(s.create_folder("a «b»", None).expect_err("quotes")),
            (
                "name_quotes".into(),
                json!({}),
                "The name cannot contain quotation marks".into()
            )
        );
        assert_eq!(
            coded(s.create_tag("a", 16).expect_err("color")),
            (
                "invalid_color".into(),
                json!({ "color": "16", "max": "15" }),
                "Invalid color: 16 (expected 0 to 15)".into()
            )
        );
        let tag = s.create_tag("Work", 0).expect("tag");
        assert_eq!(
            coded(s.create_tag(" work ", 1).expect_err("duplicate")),
            (
                "tag_exists".into(),
                json!({ "name": "work" }),
                "A tag named \"work\" already exists".into()
            )
        );
        s.create_folder("Box", None).expect("folder");
        assert_eq!(
            coded(s.create_folder("BOX", None).expect_err("duplicate")),
            (
                "folder_exists".into(),
                json!({ "name": "BOX" }),
                "A folder named \"BOX\" already exists".into()
            )
        );
        assert_eq!(
            coded(
                s.update_tag("t-nope", None, Some(1))
                    .expect_err("unknown tag")
            ),
            (
                "tag_not_found".into(),
                json!({ "id": "t-nope" }),
                "Tag not found: t-nope".into()
            )
        );
        assert_eq!(
            coded(s.rename_folder("f-nope", "x").expect_err("unknown folder")),
            (
                "folder_not_found".into(),
                json!({ "id": "f-nope" }),
                "Folder not found: f-nope".into()
            )
        );
        assert!(s.update_tag(&tag, None, Some(2)).is_ok());
    }

    #[test]
    fn colors_must_be_in_the_palette() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        assert!(s.create_tag("a", 15).is_ok());
        assert!(s.create_tag("b", TAG_COLOR_COUNT).is_err());
        let id = s.data().tags[0].id.clone();
        assert!(s.update_tag(&id, None, Some(16)).is_err());
    }

    #[test]
    fn update_tag_changes_only_given_fields() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let a = s.create_tag("Alpha", 1).expect("a");
        s.create_tag("Beta", 2).expect("b");
        s.update_tag(&a, None, Some(9)).expect("color");
        assert_eq!(
            (s.data().tags[0].name.as_str(), s.data().tags[0].color),
            ("Alpha", 9)
        );
        s.update_tag(&a, Some("ALPHA"), None)
            .expect("same tag, other case");
        assert_eq!(
            (s.data().tags[0].name.as_str(), s.data().tags[0].color),
            ("ALPHA", 9)
        );
        assert!(s.update_tag(&a, Some("beta"), None).is_err());
        assert!(s.update_tag("t_nope", Some("x"), None).is_err());
        assert_eq!(store(&dir).data(), s.data());
    }

    #[test]
    fn renaming_rewrites_the_stored_queries_of_folders() {
        // R3: "Rerun the original search" must stay correct after a rename.
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("Processed", 0).expect("tag");
        let docs = s.create_folder("Docs", None).expect("docs");
        let todo = s
            .create_folder("To do", Some("-tag:Processed from:x"))
            .expect("todo");
        let mixed = s
            .create_folder(
                "Mixed",
                Some("(tag:\"processed\" OR folder:Docs) subject:\"tag:Processed\""),
            )
            .expect("mixed");
        let other = s
            .create_folder("Other", Some("tag:Processing"))
            .expect("other");
        let query_of = |s: &AnnotationStore, id: &str| {
            s.data()
                .folders
                .iter()
                .find(|f| f.id == id)
                .and_then(|f| f.query.clone())
        };

        s.update_tag(&t, None, Some(3)).expect("colour only");
        assert_eq!(
            query_of(&s, &todo).as_deref(),
            Some("-tag:Processed from:x")
        );
        s.update_tag(&t, Some("Done"), None).expect("rename tag");
        assert_eq!(query_of(&s, &todo).as_deref(), Some("-tag:\"Done\" from:x"));
        assert_eq!(
            query_of(&s, &mixed).as_deref(),
            Some("(tag:\"Done\" OR folder:Docs) subject:\"tag:Processed\"")
        );
        assert_eq!(query_of(&s, &other).as_deref(), Some("tag:Processing"));
        assert_eq!(query_of(&s, &docs), None);

        s.rename_folder(&docs, "Documents 2026")
            .expect("rename folder");
        assert_eq!(
            query_of(&s, &mixed).as_deref(),
            Some("(tag:\"Done\" OR folder:\"Documents 2026\") subject:\"tag:Processed\"")
        );
        // Persisted in the same write; the view sent to the frontend follows.
        assert_eq!(store(&dir).data(), s.data());
        let view = s.view("m");
        let todo_view = view.folders.iter().find(|f| f.id == todo).expect("todo");
        assert_eq!(todo_view.query.as_deref(), Some("-tag:\"Done\" from:x"));
    }

    #[test]
    fn delete_tag_and_folder_remove_their_references() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let f = s.create_folder("F", Some("from:x")).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), &[t1.clone(), t2.clone()], &[])
            .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:b", "seq:3"]))
            .expect("folder");
        s.set_resolution(vec![
            (1, "mid:a".into()),
            (2, "mid:b".into()),
            (3, "seq:3".into()),
        ]);

        s.delete_tag(&t1).expect("delete t1");
        assert_eq!(s.data().messages["mid:a"].tags, vec![t2.clone()]);
        s.delete_tag(&t2).expect("delete t2");
        // mid:a has nothing left: removed from the file and from the resolution.
        assert!(!s.data().messages.contains_key("mid:a"));
        assert_eq!(s.data().messages["mid:b"].folders, vec![f.clone()]);
        let mut m = summary(1);
        s.decorate(&mut m);
        assert!(m.tag_ids.is_empty());

        s.delete_folder(&f).expect("delete folder");
        assert!(s.data().messages.is_empty());
        assert!(s.delete_folder(&f).is_err());
        assert!(s.delete_tag(&t1).is_err());
        let json = on_disk(&s);
        assert_eq!(json["messages"], serde_json::json!({}));
        assert_eq!(json["tags"], serde_json::json!([]));
    }

    #[test]
    fn folder_query_is_trimmed_and_optional() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let a = s
            .create_folder("A", Some("  label:Invoices after:2026 "))
            .expect("a");
        s.create_folder("B", Some("   ")).expect("b");
        s.create_folder("C", None).expect("c");
        assert!(a.starts_with("f_"));
        let view = s.view("m");
        let queries: Vec<Option<&str>> = view.folders.iter().map(|f| f.query.as_deref()).collect();
        assert_eq!(queries, vec![Some("label:Invoices after:2026"), None, None]);
        assert!(view.folders.iter().all(|f| f.created_at > 0));
    }

    #[test]
    fn set_tags_adds_removes_and_rejects_unknown_tags_atomically() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let added = s
            .set_tags(&keys(&["mid:a", "seq:4"]), std::slice::from_ref(&t1), &[])
            .expect("add");
        assert_eq!(added, keys(&["mid:a", "seq:4"]));
        let before = s.data().clone();
        assert!(
            s.set_tags(&keys(&["mid:a"]), &["t_unknown".into()], &[])
                .is_err()
        );
        assert!(
            s.set_tags(&keys(&["mid:a"]), &[], &["t_unknown".into()])
                .is_err()
        );
        assert_eq!(s.data(), &before);
        assert_eq!(store(&dir).data(), &before);
        // Addition + removal in the same call; removal on a key that is not annotated: no effect.
        let added = s
            .set_tags(
                &keys(&["mid:a", "mid:new"]),
                std::slice::from_ref(&t2),
                std::slice::from_ref(&t1),
            )
            .expect("mixed");
        assert_eq!(added, keys(&["mid:new"]));
        assert_eq!(s.data().messages["mid:a"].tags, vec![t2.clone()]);
        s.set_tags(&keys(&["mid:other"]), &[], std::slice::from_ref(&t1))
            .expect("noop");
        assert!(!s.data().messages.contains_key("mid:other"));
        s.set_tags(&keys(&["seq:4"]), &[], std::slice::from_ref(&t1))
            .expect("remove last");
        assert!(!s.data().messages.contains_key("seq:4"));
    }

    #[test]
    fn references_follow_creation_order() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let z = s.create_tag("Zebra", 0).expect("z");
        let a = s.create_tag("Bee", 1).expect("a");
        s.set_tags(&keys(&["mid:x"]), std::slice::from_ref(&a), &[])
            .expect("a");
        s.set_tags(&keys(&["mid:x"]), &[z.clone(), a.clone()], &[])
            .expect("z");
        assert_eq!(s.data().messages["mid:x"].tags, vec![z.clone(), a.clone()]);
        s.set_resolution(vec![(5, "mid:x".into())]);
        let mut m = summary(5);
        s.decorate(&mut m);
        assert_eq!(m.tag_ids, vec![z, a]);
        assert!(m.folder_ids.is_empty());
        // View: sorted by name (case ignored), not by creation.
        let names: Vec<String> = s.view("m").tags.into_iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["Bee".to_string(), "Zebra".to_string()]);
    }

    #[test]
    fn folder_membership_is_idempotent() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let f = s.create_folder("F", None).expect("f");
        assert_eq!(
            s.add_to_folder(&f, &keys(&["mid:a"])).expect("1"),
            keys(&["mid:a"])
        );
        assert!(
            s.add_to_folder(&f, &keys(&["mid:a"]))
                .expect("2")
                .is_empty()
        );
        assert_eq!(s.data().messages["mid:a"].folders, vec![f.clone()]);
        s.remove_from_folder(&f, &keys(&["mid:a", "mid:never"]))
            .expect("rm");
        s.remove_from_folder(&f, &keys(&["mid:a"]))
            .expect("rm again");
        assert!(s.data().messages.is_empty());
        assert!(s.add_to_folder("f_nope", &keys(&["mid:a"])).is_err());
        assert!(s.remove_from_folder("f_nope", &keys(&["mid:a"])).is_err());
    }

    #[test]
    fn counts_use_resolved_messages() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(
            &keys(&["mid:dup", "mid:gone", "seq:7"]),
            std::slice::from_ref(&t),
            &[],
        )
        .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:dup"])).expect("folder");
        // Without resolution (mailbox not ready): one unit per key.
        assert_eq!(s.view("m").tags[0].count, 3);
        // Duplicated Message-ID → 2 messages; key not found → not counted.
        s.set_resolution(vec![
            (1, "mid:dup".into()),
            (9, "mid:dup".into()),
            (7, "seq:7".into()),
            (8, "mid:not-annotated".into()),
        ]);
        let view = s.view("m");
        assert_eq!(view.tags[0].count, 3);
        assert_eq!(view.folders[0].count, 2);
        assert_eq!(s.ids_with_tag(&t), vec![1, 7, 9]);
        assert_eq!(s.ids_in_folder(&f), vec![1, 9]);
        let mut m = summary(9);
        s.decorate(&mut m);
        assert_eq!(
            (m.tag_ids, m.folder_ids),
            (vec![t.clone()], vec![f.clone()])
        );
        let mut unannotated = summary(8);
        s.decorate(&mut unannotated);
        assert!(unannotated.tag_ids.is_empty() && unannotated.folder_ids.is_empty());
        // New key resolved incrementally.
        s.set_tags(&keys(&["mid:late"]), std::slice::from_ref(&t), &[])
            .expect("late");
        s.extend_resolution(vec![(20, "mid:late".into())]);
        assert_eq!(s.view("m").tags[0].count, 4);
        s.clear_resolution();
        assert!(!s.is_resolved());
        assert!(s.ids_with_tag(&t).is_empty());
    }

    #[test]
    fn resolving_many_duplicate_message_ids_is_linear() {
        // SEC2-3: 100,000 messages sharing a Message-ID (forged mbox, mass mailing).
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        s.set_tags(&keys(&["mid:dup"]), std::slice::from_ref(&t), &[])
            .expect("tag");
        let pairs: Vec<(u64, String)> = (0..100_000u64).map(|id| (id, "mid:dup".into())).collect();
        let start = std::time::Instant::now();
        s.set_resolution(pairs.clone());
        s.extend_resolution(pairs);
        let elapsed = start.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(2), "{elapsed:?}");
        assert_eq!(s.view("m").tags[0].count, 100_000);
        assert_eq!(s.ids_with_tag(&t).len(), 100_000);
    }

    #[test]
    fn resolve_query_replaces_tags_and_folders_by_id_sets() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("Client Atlas", 0).expect("t");
        let f = s.create_folder("Invoices", None).expect("f");
        s.set_tags(&keys(&["mid:a"]), &[t], &[]).expect("tag");
        s.add_to_folder(&f, &keys(&["mid:b"])).expect("folder");
        s.set_resolution(vec![(3, "mid:a".into()), (4, "mid:b".into())]);

        let mut root =
            crate::query::parse("tag:\"client atlas\" -folder:INVOICES OR tag:Unknown").root;
        let warnings = s.resolve_query(&mut root);
        assert_eq!(
            warnings,
            vec![Warning::new(
                WarningCode::UnknownTag,
                [("name", "Unknown".to_string())]
            )]
        );
        assert_eq!(warnings[0].message, "Unknown tag: \"Unknown\"");
        assert_eq!(
            root.to_string(),
            "(and ids[3] (or (and ALL (not ids[4])) ids[]))"
        );
        let mut folder = Node::Folder("Nowhere".into());
        assert_eq!(
            s.resolve_query(&mut folder),
            vec![Warning::new(
                WarningCode::UnknownFolder,
                [("name", "Nowhere".to_string())]
            )]
        );
        assert_eq!(folder, Node::IdSet(Vec::new()));
        let mut plain = crate::query::parse("from:alice").root;
        assert!(s.resolve_query(&mut plain).is_empty());
        assert_eq!(plain.to_string(), "from:alice");
    }

    #[test]
    fn corrupt_or_unknown_version_file_is_set_aside() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, b"{not json").expect("write");
        let mut s = AnnotationStore::load(path.clone());
        assert!(s.data().tags.is_empty());
        assert!(!path.exists(), "corrupt file renamed");
        let backups = |dir: &Path| -> Vec<String> {
            std::fs::read_dir(dir)
                .expect("ls")
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("0123456789abcdef.json.bak-"))
                .collect()
        };
        let parent = path.parent().expect("parent").to_path_buf();
        assert_eq!(backups(&parent).len(), 1);
        assert_eq!(
            std::fs::read(parent.join(&backups(&parent)[0])).expect("bak"),
            b"{not json"
        );
        // Normal resumption.
        s.create_tag("After", 0).expect("create");
        assert_eq!(store(&dir).data().tags.len(), 1);

        std::fs::write(&path, br#"{"version": 99, "tags": []}"#).expect("write");
        let s = AnnotationStore::load(path.clone());
        assert!(s.data().tags.is_empty());
        assert_eq!(backups(&parent).len(), 2, "distinct second backup");
    }

    #[test]
    fn loading_repairs_inconsistent_content() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let json = serde_json::json!({
            "version": 1,
            "tags": [
                {"id": "t_b", "name": "B", "color": 99, "created_at": 1},
                {"id": "t_a", "name": "A", "color": 2},
                {"id": "t_b", "name": "Duplicate", "color": 1},
            ],
            "folders": [{"id": "f_1", "name": "F"}],
            "messages": {
                "mid:x": {"tags": ["t_a", "t_ghost", "t_b", "t_a"], "folders": ["f_ghost"]},
                "mid:y": {"tags": ["t_ghost"]},
                "seq:2": {"folders": ["f_1"]}
            }
        });
        std::fs::write(&path, json.to_string()).expect("write");
        let s = AnnotationStore::load(path);
        let data = s.data();
        assert_eq!(data.tags.len(), 2);
        assert_eq!(
            data.tags[0].color, 0,
            "colour outside the palette brought back to 0"
        );
        assert_eq!(data.messages["mid:x"].tags, keys(&["t_b", "t_a"]));
        assert!(data.messages["mid:x"].folders.is_empty());
        assert!(!data.messages.contains_key("mid:y"));
        assert_eq!(data.messages["seq:2"].folders, keys(&["f_1"]));
    }

    #[test]
    fn unreadable_file_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        // A directory instead of the file: the read fails (neither missing nor corrupt).
        std::fs::create_dir_all(&path).expect("mkdir");
        let mut s = AnnotationStore::load(path.clone());
        let err = s.create_tag("x", 0).expect_err("refused");
        assert!(err.to_string().contains("unreadable"), "{err}");
        assert!(path.is_dir());
        assert!(s.data().tags.is_empty());
    }

    #[test]
    fn failed_write_leaves_the_store_unchanged() {
        let dir = tempfile::tempdir().expect("tmp");
        // The parent directory is a file: creation impossible.
        std::fs::write(dir.path().join(ANNOTATIONS_DIR), b"x").expect("write");
        let mut s = store(&dir);
        assert!(s.create_tag("x", 0).is_err());
        assert!(s.data().tags.is_empty());
    }

    #[test]
    fn file_is_compact_and_unchanged_assignments_are_not_rewritten() {
        // R4: compact JSON; an assignment without effect does not rewrite the file.
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), std::slice::from_ref(&t), &[])
            .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:a"])).expect("folder");
        let bytes = std::fs::read(s.path()).expect("read");
        assert!(!bytes.contains(&b'\n'), "compact JSON expected");
        assert_eq!(store(&dir).data(), s.data());
        // An atomic write replaces the file (new inode, new mtime): neither must change.
        let identity = |path: &Path| {
            let meta = std::fs::metadata(path).expect("meta");
            #[cfg(unix)]
            let ino = std::os::unix::fs::MetadataExt::ino(&meta);
            #[cfg(not(unix))]
            let ino = 0u64;
            (ino, meta.modified().expect("mtime"))
        };
        let before = identity(s.path());
        s.set_tags(&keys(&["mid:a"]), std::slice::from_ref(&t), &[])
            .expect("already tagged");
        s.add_to_folder(&f, &keys(&["mid:a"]))
            .expect("already in the folder");
        s.remove_from_folder(&f, &keys(&["mid:zz"]))
            .expect("absent");
        assert_eq!(
            identity(s.path()),
            before,
            "no write for an assignment without effect"
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_assignment_write_restores_only_the_touched_keys() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), std::slice::from_ref(&t), &[])
            .expect("tags");
        s.set_resolution(vec![(1, "mid:a".into()), (2, "mid:b".into())]);
        let before = s.data().clone();
        let parent = s.path().parent().expect("parent").to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::File::create(parent.join("probe")).is_ok();
        if !writable {
            assert!(
                s.set_tags(&keys(&["mid:a", "mid:new"]), &[], std::slice::from_ref(&t))
                    .is_err()
            );
            assert!(s.add_to_folder(&f, &keys(&["mid:b", "mid:c"])).is_err());
            assert!(
                s.remove_from_folder(&f, &keys(&["mid:b"])).is_ok(),
                "no effect: no write"
            );
            assert!(s.create_tag("U", 2).is_err());
            assert!(s.update_tag(&t, Some("Renamed"), Some(4)).is_err());
            assert!(s.create_folder("G", Some("tag:T")).is_err());
            assert!(s.rename_folder(&f, "F2").is_err());
            assert_eq!(s.data(), &before);
            assert_eq!(s.ids_with_tag(&t), vec![1, 2]);
        }
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(store(&dir).data(), &before);
    }

    #[test]
    fn generated_ids_are_unique_and_prefixed() {
        let mut seen = HashSet::new();
        for _ in 0..2_000 {
            let id = new_id("t", |id| seen.contains(id));
            assert!(id.starts_with("t_"));
            assert!(id[2..].bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(seen.insert(id));
        }
        // Systematic collisions on 6 hex: switch to 16 hex.
        let long = new_id("f", |id| id.len() == 8);
        assert_eq!(long.len(), 18);
    }

    #[test]
    fn delete_file_is_idempotent() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        s.create_tag("x", 0).expect("create");
        assert!(s.path().is_file());
        s.delete_file().expect("delete");
        assert!(!s.path().exists());
        s.delete_file().expect("again");
    }

    fn parsed(message_id: Option<&str>, subject: &str, body: &str) -> ParsedMessage {
        ParsedMessage {
            message_id: message_id.map(str::to_string),
            subject: Some(subject.to_string()),
            date_raw: Some("Mon, 1 Jan 2024 00:00:00 +0000".into()),
            from: vec![crate::mbox::Address {
                name: Some("Alice".into()),
                address: Some("a@b.c".into()),
            }],
            text_body: Some(body.to_string()),
            ..ParsedMessage::default()
        }
    }

    #[test]
    fn message_key_prefers_message_id() {
        let key = |mid: Option<&str>| message_key(&parsed(mid, "S", "body"));
        assert_eq!(key(Some(" ABC@x.fr ")), "mid:abc@x.fr");
        // ASCII case only: the key is identical to the indexed one (`message_key` field).
        assert_eq!(key(Some("<Ab@X>")), "mid:<ab@x>");
        // Without a usable Message-ID: content key, whatever the reason.
        let content = content_key(&parsed(None, "S", "body"));
        assert!(
            content.starts_with("h:") && content.len() == 34,
            "{content}"
        );
        assert!(content[2..].bytes().all(|b| b.is_ascii_hexdigit()));
        let huge = "a".repeat(MAX_MESSAGE_ID_KEY_BYTES + 1);
        for absent in [None, Some(""), Some("   "), Some(huge.as_str())] {
            assert_eq!(key(absent), content, "{absent:?}");
        }
    }

    #[test]
    fn content_key_ignores_position_status_headers_and_line_endings() {
        // ANN-R1: the key depends neither on the position nor on the headers rewritten by clients.
        let base = parsed(None, "Draft A", "line 1\nline 2\n");
        let key = content_key(&base);
        let mut rewritten = base.clone();
        rewritten.size += 40;
        rewritten.headers.push(crate::mbox::Header {
            name: "X-Mozilla-Status".into(),
            value: "0001".into(),
        });
        rewritten.labels.push("Opened".into());
        rewritten.date = Some(1);
        rewritten.text_body = Some("line 1\r\nline 2\r\n".into());
        assert_eq!(content_key(&rewritten), key);
        // Different content: different key.
        for other in [
            parsed(None, "Draft B", "line 1\nline 2\n"),
            parsed(None, "Draft A", "line 1\nother\n"),
            ParsedMessage {
                date_raw: Some("Tue, 2 Jan 2024 00:00:00 +0000".into()),
                ..base.clone()
            },
            ParsedMessage {
                to: vec![crate::mbox::Address {
                    name: None,
                    address: Some("x@y.z".into()),
                }],
                ..base.clone()
            },
        ] {
            assert_ne!(content_key(&other), key);
        }
        // Adjacent fields not mixed up ("ab" + "c" ≠ "a" + "bc").
        let a = ParsedMessage {
            subject: Some("ab".into()),
            text_body: Some("c".into()),
            ..ParsedMessage::default()
        };
        let b = ParsedMessage {
            subject: Some("a".into()),
            text_body: Some("bc".into()),
            ..ParsedMessage::default()
        };
        assert_ne!(content_key(&a), content_key(&b));
    }

    #[test]
    fn rename_keys_merges_into_existing_targets() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["seq:1"]), std::slice::from_ref(&t2), &[])
            .expect("seq1");
        s.add_to_folder(&f, &keys(&["seq:1", "seq:7"]))
            .expect("seq");
        s.set_tags(&keys(&["h:aa"]), std::slice::from_ref(&t1), &[])
            .expect("h");
        s.set_tags(
            &keys(&["seq:x", "mid:seq:3"]),
            std::slice::from_ref(&t1),
            &[],
        )
        .expect("others");
        let mut legacy = s.legacy_position_keys();
        legacy.sort();
        assert_eq!(
            legacy,
            vec![("seq:1".to_string(), 1), ("seq:7".to_string(), 7)]
        );
        s.set_resolution(vec![(1, "seq:1".into())]);
        s.rename_keys(&[
            ("seq:1".into(), "h:aa".into()),
            ("seq:7".into(), "orphan:seq:7".into()),
        ])
        .expect("rename");
        assert!(!s.is_resolved(), "resolution to be rebuilt");
        let data = s.data();
        assert!(!data.messages.contains_key("seq:1"));
        assert_eq!(data.messages["h:aa"].tags, vec![t1.clone(), t2.clone()]);
        assert_eq!(data.messages["h:aa"].folders, vec![f.clone()]);
        assert_eq!(data.messages["orphan:seq:7"].folders, vec![f.clone()]);
        assert!(s.legacy_position_keys().is_empty());
        assert_eq!(store(&dir).data(), s.data());
        assert!(s.file_mtime().is_some());
    }

    // ------------------------------------------------ cross-process protocol (v0.4)

    #[test]
    fn two_stores_on_one_file_never_lose_an_update() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut app = store(&dir);
        let mut agent = store(&dir);
        let t = app.create_tag("Work", 1).expect("app tag");
        // The agent's in-memory copy is stale: its write reloads the file first.
        let f = agent.create_folder("Invoices", None).expect("agent folder");
        agent
            .set_tags(&keys(&["mid:a"]), std::slice::from_ref(&t), &[])
            .expect("agent tags");
        let on = on_disk(&app);
        assert_eq!(on["tags"].as_array().map(Vec::len), Some(1));
        assert_eq!(on["folders"].as_array().map(Vec::len), Some(1));
        // The app writes again: the agent's folder and assignment survive.
        app.create_tag("Personal", 2).expect("second app tag");
        let on = on_disk(&app);
        assert_eq!(on["tags"].as_array().map(Vec::len), Some(2));
        assert_eq!(on["folders"][0]["id"], f.as_str());
        assert_eq!(on["messages"]["mid:a"]["tags"][0], t.as_str());
        // The lock file is left in place.
        let lock = app.path().with_file_name("0123456789abcdef.json.lock");
        assert!(lock.is_file());
    }

    #[test]
    fn refresh_reloads_changes_made_by_another_store() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut app = store(&dir);
        app.set_resolution(Vec::new());
        assert!(!app.refresh(), "nothing changed yet");
        let mut agent = store(&dir);
        agent.create_tag("From agent", 3).expect("tag");
        assert!(app.refresh());
        assert!(!app.is_resolved(), "resolution forgotten after a reload");
        assert_eq!(app.data().tags[0].name, "From agent");
        assert!(!app.refresh(), "second refresh is a no-op");
        agent.delete_file().expect("delete");
        assert!(app.refresh());
        assert!(app.data().tags.is_empty());
    }

    #[test]
    fn read_only_load_has_no_side_effect() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        // Missing file: nothing is created by the load.
        let s = AnnotationStore::load_read_only(path.clone());
        assert!(!s.is_unavailable());
        assert!(!path.exists() && !path.parent().expect("parent").exists());
        // Corrupt file: kept as is, store unavailable, writes refused.
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, b"{not json").expect("write");
        let mut s = AnnotationStore::load_read_only(path.clone());
        assert!(s.is_unavailable());
        assert!(s.data().tags.is_empty());
        assert!(s.create_tag("x", 0).is_err());
        assert_eq!(std::fs::read(&path).expect("read"), b"{not json");
        let names: Vec<String> = std::fs::read_dir(path.parent().expect("parent"))
            .expect("ls")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["0123456789abcdef.json".to_string()],
            "no backup made"
        );
        // Legacy keys stay untouched.
        std::fs::write(&path, br#"{"version":1,"tags":[{"id":"t_a","name":"A","color":0}],"messages":{"seq:4":{"tags":["t_a"]}}}"#)
            .expect("write");
        let s = AnnotationStore::load_read_only(path.clone());
        assert_eq!(s.legacy_position_keys(), vec![("seq:4".to_string(), 4)]);
    }

    #[test]
    fn write_check_runs_under_the_lock_and_can_refuse() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let allowed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = std::sync::Arc::clone(&allowed);
        s.set_write_check(Some(WriteCheck::new(move || {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                Ok(())
            } else {
                Err(AppError::Other("revoked".into()))
            }
        })));
        s.create_tag("ok", 0).expect("allowed");
        allowed.store(false, std::sync::atomic::Ordering::SeqCst);
        let err = s.create_tag("no", 0).expect_err("refused");
        assert_eq!(err.to_string(), "revoked");
        assert_eq!(store(&dir).data().tags.len(), 1);
    }

    #[test]
    fn file_corrupted_by_another_process_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        s.create_tag("a", 0).expect("tag");
        std::fs::write(s.path(), b"garbage").expect("corrupt");
        assert!(s.create_tag("b", 0).is_err());
        assert_eq!(std::fs::read(s.path()).expect("read"), b"garbage");
    }

    #[test]
    fn transactions_see_tags_by_id_then_name() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("Work", 0).expect("tag");
        let f = s.create_folder("Inbox zero", None).expect("folder");
        assert_eq!(s.tag_by_ref(&t).map(|x| x.name.as_str()), Some("Work"));
        assert_eq!(
            s.tag_by_ref("WORK").map(|x| x.id.as_str()),
            Some(t.as_str())
        );
        assert_eq!(
            s.folder_by_ref("inbox ZERO").map(|x| x.id.as_str()),
            Some(f.as_str())
        );
        assert!(s.tag_by_ref("nope").is_none());
        // Nested mutators inside one transaction do not deadlock on the lock.
        s.transact(|s| {
            s.create_tag("Second", 1)?;
            s.create_folder("Other", None)
        })
        .expect("transaction");
        assert_eq!(store(&dir).data().tags.len(), 2);
    }
}
