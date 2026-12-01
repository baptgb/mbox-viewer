//! Pipeline d'indexation : mbox → `MboxSplitter` → `parse_message` (parallèle) → index.
//!
//! Contrat :
//! - Progression émise via `on_progress` au plus ~10 fois par seconde, puis une dernière fois
//!   avec la phase finale (`Done`, `Cancelled` ou `Failed`).
//! - `cancel` vérifié régulièrement ; si positionné → `Err(AppError::Cancelled)` et le dossier
//!   d'index est supprimé.
//! - Un message illisible n'interrompt jamais l'indexation : il est indexé dégradé et compté
//!   dans `errors`.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexingPhase {
    Scanning,
    Indexing,
    Committing,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexingProgress {
    pub mailbox_id: String,
    pub phase: IndexingPhase,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub messages: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    /// Message d'erreur en phase `Failed`.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexingSummary {
    pub messages: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    pub total_bytes: u64,
}

/// Indexe entièrement `mbox_path` dans `index_dir` (créé/vidé).
pub fn index_mailbox(
    mailbox_id: &str,
    mbox_path: &Path,
    index_dir: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(IndexingProgress),
) -> Result<IndexingSummary> {
    let _ = (mailbox_id, mbox_path, index_dir, cancel, on_progress);
    todo!("index::indexer::index_mailbox")
}
