//! Read-only view of the app data for the MCP server. It never writes `mailboxes.json`,
//! `settings.json`, an index or an annotation file on a read, never takes the instance lock and
//! never runs the startup migration or cleanup of the app (unlike `AppState`).
//!
//! - The registry is reparsed from `mailboxes.json` on every request (mailboxes the user opens
//!   later appear without a client restart); entries whose id is not well formed are dropped.
//! - A mailbox is ready when its mbox file still has the size and mtime recorded in the registry
//!   and in `indexes/<id>/mailbox-meta.json`, with the current index format. Message bodies are
//!   reread only after checking that signature again: a changed or missing file would make the
//!   stored offsets point at the wrong bytes.
//! - The tantivy index is opened inside the request and dropped before the reply; no index is
//!   kept across requests, so the app can always swap a rebuilt index into place (Windows cannot
//!   rename a directory whose files another process keeps open or mapped). "Read-only" is
//!   logical: tantivy's reader still creates and locks `.tantivy-meta.lock` in the index
//!   directory, which therefore needs write access.

use std::path::{Path, PathBuf};

use super::policy::ToolError;
use crate::annotations::AnnotationStore;
use crate::index::MailboxIndex;
use crate::index::indexer::read_meta;
use crate::index::schema::INDEX_FORMAT_VERSION;
use crate::mbox::read_message_at;
use crate::state::{
    INDEXES_DIR, MailboxMeta, REGISTRY_FILE, STAGING_SUFFIX, file_signature, file_stem_name,
    is_valid_mailbox_id,
};

/// Mailboxes registered by the app (`mailboxes.json`), read-only.
#[derive(Debug, Clone, Default)]
pub struct Registry {
    entries: Vec<MailboxMeta>,
}

impl Registry {
    /// Parses `mailboxes.json`; missing, unreadable or corrupt → empty (fail closed).
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(REGISTRY_FILE);
        let entries: Vec<MailboxMeta> = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("{} unreadable: {e}", path.display());
                Vec::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                log::warn!("cannot read {}: {e}", path.display());
                Vec::new()
            }
        };
        let entries = entries
            .into_iter()
            .filter(|meta| is_valid_mailbox_id(&meta.id))
            .collect();
        Registry { entries }
    }

    pub fn get(&self, id: &str) -> Option<&MailboxMeta> {
        self.entries.iter().find(|meta| meta.id == id)
    }

    pub fn entries(&self) -> &[MailboxMeta] {
        &self.entries
    }
}

/// Display name of a registered mailbox (file name without extension).
pub fn name_of(meta: &MailboxMeta) -> String {
    file_stem_name(Path::new(&meta.path))
}

pub fn index_dir(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join(INDEXES_DIR).join(id)
}

fn staging_dir(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join(INDEXES_DIR).join(format!("{id}{STAGING_SUFFIX}"))
}

/// Status of a registered mailbox seen from the server: `ready`, `indexing`, `missing` (file
/// not found), `stale` (file modified since indexing, or outdated index) or `error`.
pub fn status_of(data_dir: &Path, meta: &MailboxMeta) -> &'static str {
    let Ok(signature) = file_signature(Path::new(&meta.path)) else {
        return "missing";
    };
    if signature != (meta.size_bytes, meta.modified_at) {
        return "stale";
    }
    match read_meta(&index_dir(data_dir, &meta.id)) {
        Some(index_meta)
            if index_meta.id == meta.id
                && (index_meta.size_bytes, index_meta.modified_at) == signature
                && index_meta.index_format == INDEX_FORMAT_VERSION =>
        {
            "ready"
        }
        _ if staging_dir(data_dir, &meta.id).exists() => "indexing",
        Some(index_meta) if index_meta.id == meta.id => "stale",
        _ => "error",
    }
}

/// A ready mailbox with its index opened for the duration of one request.
pub struct ReadyMailbox {
    pub meta: MailboxMeta,
    pub name: String,
    pub path: PathBuf,
    pub index: MailboxIndex,
    data_dir: PathBuf,
}

impl ReadyMailbox {
    /// Opens the index of a ready mailbox; `mailbox_not_ready` otherwise. A failed opening is
    /// retried once at once (directory missing or half-swapped during a reindex).
    pub fn open(data_dir: &Path, meta: &MailboxMeta) -> Result<Self, ToolError> {
        let name = name_of(meta);
        let status = status_of(data_dir, meta);
        if status != "ready" {
            return Err(ToolError::mailbox_not_ready(&name, status));
        }
        let dir = index_dir(data_dir, &meta.id);
        let index = MailboxIndex::open(&dir)
            .or_else(|_| MailboxIndex::open(&dir))
            .map_err(|e| {
                log::warn!("index of {} unavailable: {e}", meta.id);
                ToolError::mailbox_not_ready(&name, "being reindexed, retry in a moment")
            })?;
        Ok(ReadyMailbox {
            meta: meta.clone(),
            name,
            path: PathBuf::from(&meta.path),
            index,
            data_dir: data_dir.to_path_buf(),
        })
    }

    /// `(offset, length)` of a message; `not_found` if the id is unknown.
    pub fn location(&self, id: u64) -> Result<(u64, u64), ToolError> {
        self.index
            .location(id)
            .map_err(|e| {
                log::warn!("location of {id} in {}: {e}", self.meta.id);
                ToolError::internal()
            })?
            .ok_or_else(|| {
                ToolError::not_found(format!(
                    "No message with id {id} in this mailbox. Use search_messages to find ids."
                ))
            })
    }

    /// First `cap` bytes of the message `id`, reread from the mbox file after checking that the
    /// file is still the indexed one. Returns the bytes and the full length of the message.
    pub fn read(&self, id: u64, cap: u64) -> Result<(Vec<u8>, u64), ToolError> {
        let (offset, length) = self.location(id)?;
        match file_signature(&self.path) {
            Ok(signature) if signature == (self.meta.size_bytes, self.meta.modified_at) => {}
            Ok(_) => return Err(ToolError::mailbox_not_ready(&self.name, "stale")),
            Err(_) => return Err(ToolError::mailbox_not_ready(&self.name, "missing")),
        }
        let bytes = read_message_at(&self.path, offset, length.min(cap)).map_err(|e| {
            log::warn!("cannot reread message {id} of {}: {e}", self.meta.id);
            ToolError::mailbox_not_ready(&self.name, "stale")
        })?;
        Ok((bytes, length))
    }

    /// Annotations of the mailbox, loaded without side effects and resolved in full for this
    /// index (counts of `list_tags_and_folders`): O(annotated messages), see
    /// [`ReadyMailbox::annotations_for_query`] and [`ReadyMailbox::resolve_page`] for the
    /// per-request paths.
    pub fn annotations(&self) -> AnnotationStore {
        let mut store = self.annotations_unresolved();
        if !store.is_unavailable() {
            match self.index.ids_for_keys(&store.annotated_keys()) {
                Ok(pairs) => store.set_resolution(pairs),
                Err(e) => log::warn!("annotations of {} not resolved: {e}", self.meta.id),
            }
        }
        store
    }

    /// Annotations of the mailbox, loaded without side effects and not resolved yet.
    fn annotations_unresolved(&self) -> AnnotationStore {
        AnnotationStore::load_read_only(AnnotationStore::path_for(&self.data_dir, &self.meta.id))
    }

    /// Annotations with only the keys carrying a tag or folder named by `query` resolved (none
    /// for a query without `tag:` / `folder:` terms), ready for `resolve_query`.
    pub fn annotations_for_query(&self, query: &crate::query::Node) -> AnnotationStore {
        let mut store = self.annotations_unresolved();
        let keys = store.keys_for_query(query);
        let pairs = if keys.is_empty() {
            Vec::new()
        } else {
            self.index.ids_for_keys(&keys).unwrap_or_else(|e| {
                log::warn!("annotations of {} not resolved: {e}", self.meta.id);
                Vec::new()
            })
        };
        store.set_resolution(pairs);
        store
    }

    /// Annotations with the keys of the messages `ids` resolved (decoration of a page):
    /// O(page) whatever the number of annotated messages.
    pub fn annotations_for_page(&self, ids: &[u64]) -> AnnotationStore {
        let mut store = self.annotations_unresolved();
        store.set_resolution(Vec::new());
        self.resolve_page(&mut store, ids);
        store
    }

    /// Adds the keys of the messages `ids` to the resolution of `store`.
    pub fn resolve_page(&self, store: &mut AnnotationStore, ids: &[u64]) {
        if store.data().messages.is_empty() || ids.is_empty() {
            return;
        }
        match self.index.keys_for_ids(ids) {
            Ok(pairs) => store.extend_resolution(pairs),
            Err(e) => log::warn!("annotations of {} not resolved: {e}", self.meta.id),
        }
    }

    pub fn annotations_path(&self) -> PathBuf {
        AnnotationStore::path_for(&self.data_dir, &self.meta.id)
    }
}
