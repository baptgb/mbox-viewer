//! État applicatif partagé : registre des mailboxes, index ouverts, jobs d'indexation.
//!
//! Persistance : `app_data_dir/mailboxes.json` (liste de `MailboxMeta`) et
//! `app_data_dir/indexes/<id>/` (index tantivy + `meta.json`).
//! `mailbox_id` = 16 premiers hex de blake3(chemin canonique).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::index::indexer::IndexingProgress;
use crate::index::{LabelCount, MailboxIndex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailboxStatus {
    /// Indexation en cours (`progress` renseigné).
    Indexing,
    Ready,
    /// Fichier introuvable à la réouverture.
    Missing,
    /// Fichier modifié depuis l'indexation (taille/mtime différents).
    Stale,
    Error,
}

/// Vue d'une mailbox envoyée au frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxInfo {
    pub id: String,
    pub path: String,
    /// Nom de fichier sans extension.
    pub name: String,
    pub size_bytes: u64,
    /// mtime du fichier, secondes Unix.
    pub modified_at: i64,
    pub status: MailboxStatus,
    pub status_message: Option<String>,
    pub message_count: u64,
    pub error_count: u64,
    pub indexed_at: Option<i64>,
    pub date_min: Option<i64>,
    pub date_max: Option<i64>,
    pub labels: Vec<LabelCount>,
    pub progress: Option<IndexingProgress>,
}

/// Métadonnées persistées (`mailboxes.json` et `indexes/<id>/meta.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxMeta {
    pub id: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: i64,
    pub message_count: u64,
    pub error_count: u64,
    pub indexed_at: i64,
    pub app_version: String,
}

/// Mailbox chargée en mémoire.
pub struct MailboxEntry {
    pub info: MailboxInfo,
    pub index: Option<Arc<MailboxIndex>>,
    pub cancel: Option<Arc<AtomicBool>>,
}

#[derive(Default)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub mailboxes: Mutex<HashMap<String, MailboxEntry>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        AppState { data_dir, mailboxes: Mutex::new(HashMap::new()) }
    }

    /// Identifiant stable d'une mailbox à partir de son chemin (canonisé si possible).
    pub fn mailbox_id_for(path: &Path) -> String {
        let _ = path;
        todo!("state::AppState::mailbox_id_for")
    }

    pub fn index_dir(&self, mailbox_id: &str) -> PathBuf {
        self.data_dir.join("indexes").join(mailbox_id)
    }
}
