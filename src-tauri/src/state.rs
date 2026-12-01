//! État applicatif partagé : registre des mailboxes, index ouverts, jobs d'indexation.
//!
//! Persistance : `app_data_dir/mailboxes.json` (liste de `MailboxMeta`) et
//! `app_data_dir/indexes/<id>/` (index tantivy + `mailbox-meta.json`).
//! `mailbox_id` = 16 premiers hex de blake3(chemin canonique).
//!
//! Toutes les opérations sont utilisables sans runtime Tauri : les événements passent par le
//! trait [`Emitter`] (implémenté par `AppHandle` dans `commands`, par un collecteur en test).
//! `AppState` est un handle peu coûteux à cloner (état partagé derrière des `Arc`) : les
//! commandes le clonent pour travailler dans `spawn_blocking`, les jobs d'indexation dans
//! leur propre thread.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::commands::{InlineImage, MessageDetail};
use crate::error::{AppError, Result};
use crate::index::indexer::{IndexingPhase, IndexingProgress, index_mailbox, read_meta};
use crate::index::{
    LabelCount, MAX_SEARCH_LIMIT, MailboxIndex, SearchOptions, SearchResponse, SortOrder,
    Suggestion,
};
use crate::mbox::{Attachment, attachment_bytes, parse_message, read_message_at};

/// Version de l'application (un index créé par une autre version est considéré obsolète).
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Nombre maximal de suggestions d'expéditeurs.
pub const SUGGEST_LIMIT: usize = 10;
/// Nombre maximal de messages du fil renvoyés avec un message.
pub const THREAD_LIMIT: usize = 200;
/// Taille maximale d'une image inline encodée en data URL.
pub const INLINE_IMAGE_MAX_BYTES: usize = 2 * 1024 * 1024;

const REGISTRY_FILE: &str = "mailboxes.json";
const INDEXES_DIR: &str = "indexes";
const TEMP_SUBDIR: &str = "mbox-viewer-attachments";
const MSG_CANCELLED: &str = "Indexation annulée";
const MSG_MISSING: &str = "Fichier introuvable";
const MSG_MODIFIED: &str = "Fichier modifié depuis l'indexation";
const MSG_INCOMPLETE: &str = "Indexation incomplète";
const MSG_OTHER_VERSION: &str = "Index créé par une autre version de l'application";
const MSG_UNREADABLE_INDEX: &str = "Index illisible";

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

/// Métadonnées persistées (`mailboxes.json` et `indexes/<id>/mailbox-meta.json`).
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
    /// Jeton du job d'indexation en cours (sert aussi à reconnaître un job remplacé).
    pub cancel: Option<Arc<AtomicBool>>,
}

/// Destinataire des événements backend → frontend.
pub trait Emitter: Send + Sync {
    /// Événement `indexing-progress`.
    fn emit_progress(&self, progress: &IndexingProgress);
    /// Événement `mailbox-updated`.
    fn emit_mailbox(&self, mailbox: &MailboxInfo);
}

/// Émetteur qui ignore tout (ouvertures au démarrage sans fenêtre, tests).
pub struct NoopEmitter;

impl Emitter for NoopEmitter {
    fn emit_progress(&self, _progress: &IndexingProgress) {}
    fn emit_mailbox(&self, _mailbox: &MailboxInfo) {}
}

type JobLocks = HashMap<String, Arc<Mutex<()>>>;

#[derive(Default, Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub mailboxes: Arc<Mutex<HashMap<String, MailboxEntry>>>,
    /// Dossier temporaire des pièces jointes ouvertes (vide → dossier temporaire système).
    temp_dir: PathBuf,
    /// Un verrou par mailbox, tenu pendant toute opération qui écrit/supprime son index.
    job_locks: Arc<Mutex<JobLocks>>,
}

impl AppState {
    /// État vide (aucune lecture disque). Voir [`AppState::load`] pour restaurer le registre.
    pub fn new(data_dir: PathBuf) -> Self {
        AppState {
            data_dir,
            mailboxes: Arc::new(Mutex::new(HashMap::new())),
            temp_dir: std::env::temp_dir().join(TEMP_SUBDIR),
            job_locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// État restauré depuis `mailboxes.json` (statuts `ready` / `missing` / `stale`).
    pub fn load(data_dir: PathBuf) -> Self {
        let state = Self::new(data_dir);
        state.restore();
        state
    }

    /// Change le dossier temporaire des pièces jointes (tests).
    pub fn with_temp_dir(mut self, temp_dir: PathBuf) -> Self {
        self.temp_dir = temp_dir;
        self
    }

    /// Identifiant stable d'une mailbox à partir de son chemin (canonisé si possible).
    pub fn mailbox_id_for(path: &Path) -> String {
        let canonical = canonical_path(path).unwrap_or_else(|_| path.to_path_buf());
        let hash = blake3::hash(canonical.to_string_lossy().as_bytes());
        let hex = hash.to_hex();
        hex.as_str().get(..16).unwrap_or(hex.as_str()).to_string()
    }

    pub fn index_dir(&self, mailbox_id: &str) -> PathBuf {
        self.data_dir.join(INDEXES_DIR).join(mailbox_id)
    }

    /// Dossier où sont écrites les pièces jointes ouvertes avec l'application par défaut.
    pub fn attachments_temp_dir(&self) -> PathBuf {
        if self.temp_dir.as_os_str().is_empty() {
            std::env::temp_dir().join(TEMP_SUBDIR)
        } else {
            self.temp_dir.clone()
        }
    }

    /// Supprime les pièces jointes temporaires d'une session précédente.
    pub fn cleanup_temp(&self) {
        remove_dir_if_exists(&self.attachments_temp_dir())
            .unwrap_or_else(|e| log::warn!("nettoyage du dossier temporaire impossible : {e}"));
    }

    // ---------------------------------------------------------------- registre

    /// Ouvre (enregistre) une mailbox. Index réutilisé s'il est à jour, sinon indexation en
    /// arrière-plan. Retourne immédiatement (`ready` ou `indexing`).
    pub fn open_mailbox(&self, path: &Path, emitter: Arc<dyn Emitter>) -> Result<MailboxInfo> {
        let canonical = canonical_path(path).map_err(|e| {
            AppError::Io(std::io::Error::new(
                e.kind(),
                format!("{} : {e}", path.display()),
            ))
        })?;
        if !canonical.is_file() {
            return Err(AppError::Other(format!(
                "{} n'est pas un fichier",
                canonical.display()
            )));
        }
        let id = Self::mailbox_id_for(&canonical);
        let (size, mtime) = file_signature(&canonical)?;

        let mut map = self.lock_map();
        if let Some(entry) = map.get(&id) {
            let up_to_date = entry.info.size_bytes == size && entry.info.modified_at == mtime;
            match entry.info.status {
                MailboxStatus::Indexing => return Ok(entry.info.clone()),
                MailboxStatus::Ready if up_to_date && entry.index.is_some() => {
                    return Ok(entry.info.clone());
                }
                _ => {}
            }
        }

        let info = match self.try_reuse_index(&id, &canonical, size, mtime) {
            Ok((info, index)) => {
                log::info!("{} : index existant réutilisé", canonical.display());
                map.insert(
                    id,
                    MailboxEntry {
                        info: info.clone(),
                        index: Some(index),
                        cancel: None,
                    },
                );
                info
            }
            Err(reason) => {
                log::info!("{} : indexation ({reason})", canonical.display());
                self.start_job(&mut map, &id, &canonical, size, mtime, emitter)?
            }
        };
        self.persist(&map);
        Ok(info)
    }

    /// Mailboxes connues, triées par nom.
    pub fn list(&self) -> Vec<MailboxInfo> {
        let map = self.lock_map();
        let mut out: Vec<MailboxInfo> = map.values().map(|e| e.info.clone()).collect();
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }

    /// Oublie la mailbox : annule son indexation, supprime son index et son entrée persistée.
    /// Bloque jusqu'à la fin du job d'indexation éventuel (qui s'arrête au lot suivant).
    pub fn remove(&self, mailbox_id: &str) -> Result<()> {
        let entry = {
            let mut map = self.lock_map();
            let entry = map
                .remove(mailbox_id)
                .ok_or_else(|| AppError::MailboxNotFound(mailbox_id.to_string()))?;
            self.persist(&map);
            entry
        };
        if let Some(cancel) = &entry.cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        drop(entry);
        let lock = self.job_lock(mailbox_id);
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        remove_dir_if_exists(&self.index_dir(mailbox_id))?;
        log::info!("mailbox {mailbox_id} retirée");
        Ok(())
    }

    /// Reconstruit l'index (annule un éventuel job en cours).
    pub fn reindex(&self, mailbox_id: &str, emitter: Arc<dyn Emitter>) -> Result<MailboxInfo> {
        let mut map = self.lock_map();
        let entry = map
            .get_mut(mailbox_id)
            .ok_or_else(|| AppError::MailboxNotFound(mailbox_id.to_string()))?;
        let path = PathBuf::from(&entry.info.path);
        let (size, mtime) = match file_signature(&path) {
            Ok(sig) => sig,
            Err(e) => {
                entry.info.status = MailboxStatus::Missing;
                entry.info.status_message = Some(MSG_MISSING.to_string());
                entry.info.progress = None;
                entry.index = None;
                let info = entry.info.clone();
                self.persist(&map);
                drop(map);
                emitter.emit_mailbox(&info);
                return Err(e);
            }
        };
        if let Some(cancel) = entry.cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        entry.index = None;
        let info = self.start_job(&mut map, mailbox_id, &path, size, mtime, emitter)?;
        self.persist(&map);
        Ok(info)
    }

    /// Demande l'arrêt de l'indexation en cours (idempotent).
    pub fn cancel(&self, mailbox_id: &str) -> Result<()> {
        let map = self.lock_map();
        let entry = map
            .get(mailbox_id)
            .ok_or_else(|| AppError::MailboxNotFound(mailbox_id.to_string()))?;
        if let Some(cancel) = &entry.cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Index ouvert d'une mailbox prête.
    pub fn get_index(&self, mailbox_id: &str) -> Result<Arc<MailboxIndex>> {
        let map = self.lock_map();
        let entry = map
            .get(mailbox_id)
            .ok_or_else(|| AppError::MailboxNotFound(mailbox_id.to_string()))?;
        entry.index.clone().ok_or_else(|| {
            AppError::Index(format!(
                "la mailbox « {} » n'est pas prête ({})",
                entry.info.name,
                status_label(entry.info.status)
            ))
        })
    }

    // -------------------------------------------------------------- recherche

    /// Recherche façon Gmail (`query` vide → tous les messages). `limit` borné à 200.
    pub fn search(
        &self,
        mailbox_id: &str,
        query: &str,
        offset: usize,
        limit: usize,
        sort: Option<SortOrder>,
    ) -> Result<SearchResponse> {
        let index = self.get_index(mailbox_id)?;
        let parsed = crate::query::parse(query);
        let opts = SearchOptions {
            offset,
            limit: limit.min(MAX_SEARCH_LIMIT),
            sort: sort.unwrap_or_default(),
            with_snippets: true,
        };
        index.search(&parsed, &opts)
    }

    /// Suggestions d'expéditeurs (≤ 10).
    pub fn suggest(&self, mailbox_id: &str, prefix: &str) -> Result<Vec<Suggestion>> {
        self.get_index(mailbox_id)?
            .suggest_senders(prefix, SUGGEST_LIMIT)
    }

    // --------------------------------------------------------------- messages

    /// Octets bruts du message (enveloppe incluse), relus dans le fichier mbox.
    pub fn raw_bytes(&self, mailbox_id: &str, id: u64) -> Result<Vec<u8>> {
        let (index, path, size, mtime) = self.ready_mailbox(mailbox_id)?;
        let (offset, length) = index.location(id)?.ok_or(AppError::MessageNotFound(id))?;
        match file_signature(&path) {
            Ok(sig) if sig == (size, mtime) => {}
            Ok(_) => {
                return Err(AppError::Other(format!(
                    "{} a été modifié depuis l'indexation : réindexez la mailbox",
                    path.display()
                )));
            }
            Err(e) => return Err(e),
        }
        read_message_at(&path, offset, length)
    }

    /// Source du message (UTF-8 lossy), enveloppe incluse.
    pub fn raw_message(&self, mailbox_id: &str, id: u64) -> Result<String> {
        let bytes = self.raw_bytes(mailbox_id, id)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Message complet pour le volet de lecture.
    pub fn get_message(&self, mailbox_id: &str, id: u64) -> Result<MessageDetail> {
        let index = self.get_index(mailbox_id)?;
        let summary = index.summary(id)?.ok_or(AppError::MessageNotFound(id))?;
        let raw = self.raw_bytes(mailbox_id, id)?;
        let parsed = parse_message(&raw);
        let inline_images = inline_images(&raw, &parsed.attachments);
        let thread = index.thread(&summary.thread_id, THREAD_LIMIT)?;
        Ok(MessageDetail {
            summary,
            bcc: parsed.bcc,
            reply_to: parsed.reply_to,
            in_reply_to: parsed.in_reply_to,
            references: parsed.references,
            date_raw: parsed.date_raw,
            headers: parsed.headers,
            text_body: parsed.text_body,
            html_body: parsed.html_body,
            attachments: parsed.attachments,
            inline_images,
            thread,
        })
    }

    /// Pièce jointe décodée (`attachment_index` = position dans `MessageDetail.attachments`).
    pub fn attachment(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
    ) -> Result<(Attachment, Vec<u8>)> {
        let raw = self.raw_bytes(mailbox_id, id)?;
        attachment_bytes(&raw, attachment_index)
    }

    /// Enregistre une pièce jointe dans `dest` (écriture atomique : temporaire puis rename).
    pub fn save_attachment(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
        dest: &Path,
    ) -> Result<()> {
        let (_, bytes) = self.attachment(mailbox_id, id, attachment_index)?;
        write_atomic(dest, &bytes)
    }

    /// Écrit une pièce jointe dans le dossier temporaire de l'app et retourne son chemin.
    /// Refuse les types exécutables (à enregistrer explicitement plutôt qu'ouvrir).
    pub fn write_attachment_to_temp(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
    ) -> Result<PathBuf> {
        let (attachment, bytes) = self.attachment(mailbox_id, id, attachment_index)?;
        let name = sanitize_filename(
            attachment.filename.as_deref(),
            &attachment.mime_type,
            attachment_index,
        );
        if is_dangerous_filename(&name) {
            return Err(AppError::Other(format!(
                "Par sécurité, « {name} » ne peut pas être ouvert directement : enregistrez-le d'abord."
            )));
        }
        let safe_id: String = mailbox_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let dir = self
            .attachments_temp_dir()
            .join(format!("{safe_id}-{id}-{attachment_index}"));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(name);
        write_atomic(&path, &bytes)?;
        Ok(path)
    }

    // -------------------------------------------------------------- interne

    fn lock_map(&self) -> MutexGuard<'_, HashMap<String, MailboxEntry>> {
        self.mailboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn job_lock(&self, mailbox_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.job_locks.lock().unwrap_or_else(PoisonError::into_inner);
        locks
            .entry(mailbox_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// `(index, chemin, taille, mtime)` d'une mailbox prête.
    fn ready_mailbox(&self, mailbox_id: &str) -> Result<(Arc<MailboxIndex>, PathBuf, u64, i64)> {
        let index = self.get_index(mailbox_id)?;
        let map = self.lock_map();
        let entry = map
            .get(mailbox_id)
            .ok_or_else(|| AppError::MailboxNotFound(mailbox_id.to_string()))?;
        Ok((
            index,
            PathBuf::from(&entry.info.path),
            entry.info.size_bytes,
            entry.info.modified_at,
        ))
    }

    /// Réutilise l'index sur disque si `mailbox-meta.json` correspond au fichier ; sinon la raison.
    fn try_reuse_index(
        &self,
        id: &str,
        path: &Path,
        size: u64,
        mtime: i64,
    ) -> std::result::Result<(MailboxInfo, Arc<MailboxIndex>), &'static str> {
        let index_dir = self.index_dir(id);
        let meta = read_meta(&index_dir).ok_or(MSG_INCOMPLETE)?;
        if meta.size_bytes != size || meta.modified_at != mtime {
            return Err(MSG_MODIFIED);
        }
        if meta.app_version != APP_VERSION || meta.id != id {
            return Err(MSG_OTHER_VERSION);
        }
        let index = MailboxIndex::open(&index_dir).map_err(|e| {
            log::warn!("{} : {e}", index_dir.display());
            MSG_UNREADABLE_INDEX
        })?;
        let info = ready_info(id, path, &meta, &index).ok_or(MSG_UNREADABLE_INDEX)?;
        Ok((info, Arc::new(index)))
    }

    /// Enregistre l'entrée en statut `indexing` et lance le job dans un thread dédié.
    fn start_job(
        &self,
        map: &mut HashMap<String, MailboxEntry>,
        id: &str,
        path: &Path,
        size: u64,
        mtime: i64,
        emitter: Arc<dyn Emitter>,
    ) -> Result<MailboxInfo> {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut info = base_info(id, path, size, mtime);
        info.status = MailboxStatus::Indexing;
        info.progress = Some(IndexingProgress {
            mailbox_id: id.to_string(),
            phase: IndexingPhase::Scanning,
            bytes_read: 0,
            total_bytes: size,
            messages: 0,
            errors: 0,
            elapsed_ms: 0,
            message: None,
        });

        let state = self.clone();
        let job_id = id.to_string();
        let job_path = path.to_path_buf();
        let job_cancel = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name(format!("indexer-{id}"))
            .spawn(move || state.run_job(&job_id, &job_path, &job_cancel, emitter.as_ref()))
            .map_err(|e| AppError::Other(format!("démarrage de l'indexation impossible : {e}")))?;

        // Le job attend le verrou de la map (tenu par l'appelant) avant de publier quoi que ce
        // soit : l'entrée est donc toujours en place quand il démarre.
        map.insert(
            id.to_string(),
            MailboxEntry {
                info: info.clone(),
                index: None,
                cancel: Some(cancel),
            },
        );
        Ok(info)
    }

    /// Corps du thread d'indexation.
    fn run_job(&self, id: &str, path: &Path, cancel: &Arc<AtomicBool>, emitter: &dyn Emitter) {
        let lock = self.job_lock(id);
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let index_dir = self.index_dir(id);

        let result = if cancel.load(Ordering::SeqCst) {
            Err(AppError::Cancelled)
        } else {
            index_mailbox(id, path, &index_dir, cancel, &mut |progress| {
                self.on_job_progress(id, cancel, progress, emitter);
            })
        };
        // Ouverture de l'index hors du verrou de la map.
        let opened = result.map(|_| {
            let meta = read_meta(&index_dir);
            let index = MailboxIndex::open(&index_dir);
            (meta, index)
        });

        let mut map = self.lock_map();
        let Some(entry) = map.get_mut(id) else {
            return; // mailbox retirée entre-temps
        };
        if !entry.cancel.as_ref().is_some_and(|c| Arc::ptr_eq(c, cancel)) {
            return; // job remplacé (réindexation)
        }
        entry.cancel = None;
        entry.info.progress = None;
        match opened {
            Ok((Some(meta), Ok(index))) => match ready_info(id, path, &meta, &index) {
                Some(info) => {
                    entry.info = info;
                    entry.index = Some(Arc::new(index));
                }
                None => set_error(entry, MSG_UNREADABLE_INDEX.to_string()),
            },
            Ok((None, _)) => set_error(entry, MSG_INCOMPLETE.to_string()),
            Ok((_, Err(e))) => set_error(entry, e.to_string()),
            Err(AppError::Cancelled) => set_error(entry, MSG_CANCELLED.to_string()),
            Err(e) => set_error(entry, e.to_string()),
        }
        let info = entry.info.clone();
        self.persist(&map);
        drop(map);
        emitter.emit_mailbox(&info);
    }

    /// Mémorise la progression (si le job est toujours le job courant) et l'émet.
    fn on_job_progress(
        &self,
        id: &str,
        cancel: &Arc<AtomicBool>,
        progress: IndexingProgress,
        emitter: &dyn Emitter,
    ) {
        {
            let mut map = self.lock_map();
            let Some(entry) = map.get_mut(id) else {
                return;
            };
            if !entry.cancel.as_ref().is_some_and(|c| Arc::ptr_eq(c, cancel)) {
                return;
            }
            entry.info.progress = Some(progress.clone());
        }
        emitter.emit_progress(&progress);
    }

    /// Restaure le registre persistant.
    fn restore(&self) {
        let path = self.data_dir.join(REGISTRY_FILE);
        let metas: Vec<MailboxMeta> = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("{} illisible, ignoré : {e}", path.display());
                Vec::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                log::warn!("{} illisible, ignoré : {e}", path.display());
                Vec::new()
            }
        };
        let mut map = self.lock_map();
        for meta in metas {
            let entry = self.restored_entry(&meta);
            map.insert(meta.id.clone(), entry);
        }
        log::info!("{} mailbox(es) restaurée(s)", map.len());
    }

    fn restored_entry(&self, registered: &MailboxMeta) -> MailboxEntry {
        let path = PathBuf::from(&registered.path);
        let mut info = base_info(
            &registered.id,
            &path,
            registered.size_bytes,
            registered.modified_at,
        );
        info.message_count = registered.message_count;
        info.error_count = registered.error_count;
        info.indexed_at = (registered.indexed_at > 0).then_some(registered.indexed_at);

        let Ok((size, mtime)) = file_signature(&path) else {
            info.status = MailboxStatus::Missing;
            info.status_message = Some(MSG_MISSING.to_string());
            return MailboxEntry {
                info,
                index: None,
                cancel: None,
            };
        };
        match self.try_reuse_index(&registered.id, &path, size, mtime) {
            Ok((ready, index)) => MailboxEntry {
                info: ready,
                index: Some(index),
                cancel: None,
            },
            Err(reason) => {
                info.size_bytes = size;
                info.modified_at = mtime;
                info.status = MailboxStatus::Stale;
                info.status_message = Some(reason.to_string());
                MailboxEntry {
                    info,
                    index: None,
                    cancel: None,
                }
            }
        }
    }

    /// Écrit `mailboxes.json` (appelé avec le verrou de la map : écritures sérialisées).
    fn persist(&self, map: &HashMap<String, MailboxEntry>) {
        let mut metas: Vec<MailboxMeta> = map
            .values()
            .map(|e| MailboxMeta {
                id: e.info.id.clone(),
                path: e.info.path.clone(),
                size_bytes: e.info.size_bytes,
                modified_at: e.info.modified_at,
                message_count: e.info.message_count,
                error_count: e.info.error_count,
                indexed_at: e.info.indexed_at.unwrap_or(0),
                app_version: APP_VERSION.to_string(),
            })
            .collect();
        metas.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.id.cmp(&b.id)));
        let result = std::fs::create_dir_all(&self.data_dir)
            .map_err(AppError::from)
            .and_then(|()| write_json_atomic(&self.data_dir.join(REGISTRY_FILE), &metas));
        if let Err(e) = result {
            log::error!("écriture de {REGISTRY_FILE} impossible : {e}");
        }
    }
}

// ------------------------------------------------------------------ helpers

/// `(taille, mtime en secondes Unix)` d'un fichier.
pub fn file_signature(path: &Path) -> Result<(u64, i64)> {
    let meta = std::fs::metadata(path).map_err(|e| {
        AppError::Io(std::io::Error::new(
            e.kind(),
            format!("{} : {e}", path.display()),
        ))
    })?;
    let mtime = match meta.modified() {
        Ok(t) => match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX),
        },
        Err(_) => 0,
    };
    Ok((meta.len(), mtime))
}

/// Sérialise `value` en JSON dans `path` de façon atomique.
pub fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    write_atomic(path, &bytes)
}

/// Écrit `bytes` dans `path` via un fichier temporaire du même dossier puis `rename`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::Other(format!("chemin invalide : {}", path.display())))?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn remove_dir_if_exists(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Chemin canonique, sans préfixe `\\?\` sous Windows.
fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    {
        if let Some(simple) = strip_verbatim_prefix(&canonical.to_string_lossy()) {
            return Ok(PathBuf::from(simple));
        }
    }
    Ok(canonical)
}

/// `\\?\C:\x` → `C:\x` ; `\\?\UNC\srv\share` → `\\srv\share` ; sinon `None`.
#[cfg_attr(not(windows), allow(dead_code))]
fn strip_verbatim_prefix(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    if let Some(unc) = rest.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{unc}"));
    }
    let bytes = rest.as_bytes();
    let is_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    is_drive.then(|| rest.to_string())
}

fn file_stem_name(path: &Path) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn base_info(id: &str, path: &Path, size: u64, mtime: i64) -> MailboxInfo {
    MailboxInfo {
        id: id.to_string(),
        path: path.to_string_lossy().into_owned(),
        name: file_stem_name(path),
        size_bytes: size,
        modified_at: mtime,
        status: MailboxStatus::Error,
        status_message: None,
        message_count: 0,
        error_count: 0,
        indexed_at: None,
        date_min: None,
        date_max: None,
        labels: Vec::new(),
        progress: None,
    }
}

/// Info `ready` d'un index complet ; `None` si l'index est incohérent avec `mailbox-meta.json`.
fn ready_info(id: &str, path: &Path, meta: &MailboxMeta, index: &MailboxIndex) -> Option<MailboxInfo> {
    let stats = index
        .stats()
        .inspect_err(|e| log::warn!("statistiques de l'index {id} : {e}"))
        .ok()?;
    if stats.num_docs != meta.message_count {
        log::warn!(
            "index {id} incohérent : {} documents pour {} messages",
            stats.num_docs,
            meta.message_count
        );
        return None;
    }
    let labels = index.label_counts().unwrap_or_else(|e| {
        log::warn!("labels de l'index {id} : {e}");
        Vec::new()
    });
    let mut info = base_info(id, path, meta.size_bytes, meta.modified_at);
    info.status = MailboxStatus::Ready;
    info.message_count = meta.message_count;
    info.error_count = meta.error_count;
    info.indexed_at = Some(meta.indexed_at);
    info.date_min = stats.date_min;
    info.date_max = stats.date_max;
    info.labels = labels;
    Some(info)
}

fn set_error(entry: &mut MailboxEntry, message: String) {
    entry.index = None;
    entry.info.status = MailboxStatus::Error;
    entry.info.status_message = Some(message);
    entry.info.message_count = 0;
    entry.info.error_count = 0;
    entry.info.indexed_at = None;
    entry.info.date_min = None;
    entry.info.date_max = None;
    entry.info.labels = Vec::new();
}

fn status_label(status: MailboxStatus) -> &'static str {
    match status {
        MailboxStatus::Indexing => "indexation en cours",
        MailboxStatus::Ready => "prête",
        MailboxStatus::Missing => "fichier introuvable",
        MailboxStatus::Stale => "fichier modifié, réindexation nécessaire",
        MailboxStatus::Error => "erreur",
    }
}

/// Images inline (`Content-ID` + `image/*`, ≤ 2 Mo) en data URL base64.
fn inline_images(raw: &[u8], attachments: &[Attachment]) -> Vec<InlineImage> {
    let mut out = Vec::new();
    for (position, attachment) in attachments.iter().enumerate() {
        let Some(content_id) = attachment.content_id.as_deref().filter(|c| !c.is_empty()) else {
            continue;
        };
        let mime = attachment.mime_type.trim().to_ascii_lowercase();
        let mime_ok = mime.starts_with("image/")
            && mime
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'+' | b'-'));
        let size_ok = usize::try_from(attachment.size).is_ok_and(|s| s <= INLINE_IMAGE_MAX_BYTES);
        if !mime_ok || !size_ok {
            continue;
        }
        match attachment_bytes(raw, position) {
            Ok((_, bytes)) if bytes.len() <= INLINE_IMAGE_MAX_BYTES => {
                let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
                out.push(InlineImage {
                    content_id: content_id.to_string(),
                    mime_type: mime.clone(),
                    data_url: format!("data:{mime};base64,{data}"),
                });
            }
            Ok(_) => {}
            Err(e) => log::debug!("image inline {content_id} ignorée : {e}"),
        }
    }
    out
}

/// Longueur maximale (octets) d'un nom de fichier écrit sur disque.
const MAX_FILENAME_BYTES: usize = 200;

/// Nom de fichier sûr : sans séparateur, `..`, caractère de contrôle ni caractère interdit
/// sous Windows ; jamais vide ; nom réservé Windows préfixé.
pub fn sanitize_filename(name: Option<&str>, mime_type: &str, index: usize) -> String {
    let base = name
        .map(|n| n.rsplit(['/', '\\']).next().unwrap_or(n))
        .unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let mut out = if trimmed.is_empty() {
        format!("piece-jointe-{}{}", index + 1, extension_for_mime(mime_type))
    } else {
        trimmed.to_string()
    };
    if out.len() > MAX_FILENAME_BYTES {
        out = truncate_keeping_extension(&out, MAX_FILENAME_BYTES);
    }
    let stem_upper = out
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let reserved = RESERVED.contains(&stem_upper.as_str())
        || ((stem_upper.starts_with("COM") || stem_upper.starts_with("LPT"))
            && stem_upper.len() == 4
            && stem_upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        out.insert(0, '_');
    }
    out
}

fn truncate_keeping_extension(name: &str, max: usize) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if name.len() - dot <= 16 && dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let budget = max.saturating_sub(ext.len());
    let mut end = budget.min(stem.len());
    while end > 0 && !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{}", &stem[..end], ext)
}

fn extension_for_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "application/pdf" => ".pdf",
        "image/png" => ".png",
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "text/plain" => ".txt",
        "text/html" => ".html",
        "text/calendar" => ".ics",
        "message/rfc822" => ".eml",
        "application/zip" => ".zip",
        _ => ".bin",
    }
}

/// Extensions exécutables ou interprétées refusées par `open_attachment`.
const DANGEROUS_EXTENSIONS: &[&str] = &[
    "app", "appimage", "application", "appref-ms", "applescript", "bash", "bat", "cmd", "com",
    "command", "cpl", "csh", "desktop", "dll", "exe", "gadget", "hta", "inf", "inetloc", "ins",
    "isp", "jar", "js", "jse", "ksh", "lnk", "mpkg", "msc", "msi", "msp", "pif", "pkg", "pl",
    "ps1", "psm1", "py", "rb", "reg", "run", "scf", "scpt", "scr", "settingcontent-ms", "sh",
    "shb", "sys", "terminal", "tool", "url", "vb", "vbe", "vbs", "webloc", "workflow", "ws",
    "wsc", "wsf", "wsh", "xpi", "zsh",
];

/// `true` si l'ouverture directe du fichier pourrait exécuter du code.
pub fn is_dangerous_filename(name: &str) -> bool {
    let lower = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    match lower.rsplit_once('.') {
        Some((_, ext)) => DANGEROUS_EXTENSIONS.contains(&ext),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::indexer::META_FILE;
    use std::sync::Condvar;
    use std::time::Duration;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Progress(IndexingProgress),
        Mailbox(Box<MailboxInfo>),
    }

    /// Émetteur de test : collecte les événements et réveille les attentes.
    #[derive(Default)]
    struct Collector {
        events: Mutex<Vec<Event>>,
        changed: Condvar,
    }

    impl Collector {
        fn push(&self, e: Event) {
            self.events.lock().expect("lock").push(e);
            self.changed.notify_all();
        }

        /// Attend (sans polling) qu'un événement `mailbox-updated` satisfasse `pred`.
        fn wait_mailbox(&self, pred: impl Fn(&MailboxInfo) -> bool) -> MailboxInfo {
            let guard = self.events.lock().expect("lock");
            let (guard, timeout) = self
                .changed
                .wait_timeout_while(guard, Duration::from_secs(60), |events| {
                    !events.iter().any(|e| matches!(e, Event::Mailbox(m) if pred(m)))
                })
                .expect("wait");
            assert!(!timeout.timed_out(), "événement attendu non reçu : {guard:?}");
            guard
                .iter()
                .find_map(|e| match e {
                    Event::Mailbox(m) if pred(m) => Some(MailboxInfo::clone(m)),
                    _ => None,
                })
                .expect("événement")
        }

        fn progress(&self) -> Vec<IndexingProgress> {
            self.events
                .lock()
                .expect("lock")
                .iter()
                .filter_map(|e| match e {
                    Event::Progress(p) => Some(p.clone()),
                    Event::Mailbox(_) => None,
                })
                .collect()
        }

        fn mailbox_events(&self) -> usize {
            self.events
                .lock()
                .expect("lock")
                .iter()
                .filter(|e| matches!(e, Event::Mailbox(_)))
                .count()
        }
    }

    impl Emitter for Collector {
        fn emit_progress(&self, progress: &IndexingProgress) {
            self.push(Event::Progress(progress.clone()));
        }
        fn emit_mailbox(&self, mailbox: &MailboxInfo) {
            self.push(Event::Mailbox(Box::new(mailbox.clone())));
        }
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    struct Env {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        work: PathBuf,
        state: AppState,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().expect("tempdir");
        let data = tmp.path().join("data");
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&work).expect("mkdir");
        let state = AppState::new(data.clone()).with_temp_dir(tmp.path().join("tmp"));
        Env {
            _tmp: tmp,
            data,
            work,
            state,
        }
    }

    /// Copie une fixture dans le dossier de travail (pour pouvoir la modifier).
    fn copy_fixture(env: &Env, name: &str) -> PathBuf {
        let dest = env.work.join(name);
        std::fs::copy(fixture(name), &dest).expect("copy");
        dest
    }

    fn open_ready(env: &Env, path: &Path) -> (MailboxInfo, Arc<Collector>) {
        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .open_mailbox(path, collector.clone())
            .expect("open");
        let ready = if info.status == MailboxStatus::Ready {
            info
        } else {
            assert_eq!(info.status, MailboxStatus::Indexing);
            collector.wait_mailbox(|m| m.id == info.id && m.status != MailboxStatus::Indexing)
        };
        assert_eq!(ready.status, MailboxStatus::Ready, "{ready:?}");
        (ready, collector)
    }

    #[test]
    fn mailbox_id_is_16_hex_and_stable_across_path_spellings() {
        let env = env();
        let path = copy_fixture(&env, "bom.mbox");
        let id = AppState::mailbox_id_for(&path);
        assert_eq!(id.len(), 16);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        let indirect = env.work.join(".").join("bom.mbox");
        assert_eq!(AppState::mailbox_id_for(&indirect), id);
        let other = copy_fixture(&env, "crlf.mbox");
        assert_ne!(AppState::mailbox_id_for(&other), id);
        // Chemin inexistant : pas de panique, identifiant tout de même.
        assert_eq!(AppState::mailbox_id_for(Path::new("/nope/x.mbox")).len(), 16);
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\C:\Users\a\b.mbox").as_deref(),
            Some(r"C:\Users\a\b.mbox")
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\srv\share\b.mbox").as_deref(),
            Some(r"\\srv\share\b.mbox")
        );
        assert_eq!(strip_verbatim_prefix("/usr/x"), None);
        assert_eq!(strip_verbatim_prefix(r"\\?\Volume{x}\y"), None);
    }

    #[test]
    fn open_indexes_in_background_then_becomes_ready() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .open_mailbox(&path, collector.clone())
            .expect("open");
        assert_eq!(info.status, MailboxStatus::Indexing);
        assert_eq!(info.name, "gmail-takeout-sample");
        assert_eq!(info.id, AppState::mailbox_id_for(&path));
        assert!(info.progress.is_some());

        let ready = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(ready.message_count, 30);
        assert_eq!(ready.error_count, 0);
        assert!(ready.indexed_at.is_some());
        assert!(ready.date_min.is_some() && ready.date_max >= ready.date_min);
        assert!(ready.progress.is_none());
        let inbox = ready.labels.iter().find(|l| l.label == "Inbox").expect("Inbox");
        assert_eq!(inbox.count, 13);

        let progress = collector.progress();
        assert_eq!(progress.last().map(|p| p.phase), Some(IndexingPhase::Done));
        assert!(progress.iter().all(|p| p.mailbox_id == info.id));
        assert!(env.state.index_dir(&info.id).join(META_FILE).is_file());
        assert_eq!(env.state.list(), vec![ready]);
    }

    #[test]
    fn reopening_known_ready_path_does_not_reindex() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, first) = open_ready(&env, &path);
        let collector = Arc::new(Collector::default());
        let again = env
            .state
            .open_mailbox(&path, collector.clone())
            .expect("open");
        assert_eq!(again, ready);
        assert!(collector.progress().is_empty());
        assert_eq!(first.mailbox_events(), 1);
    }

    #[test]
    fn opening_twice_while_indexing_starts_a_single_job() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let collector = Arc::new(Collector::default());
        let a = env.state.open_mailbox(&path, collector.clone()).expect("a");
        let b = env.state.open_mailbox(&path, collector.clone()).expect("b");
        assert_eq!(a.id, b.id);
        collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        let dones = collector
            .progress()
            .iter()
            .filter(|p| p.phase == IndexingPhase::Done)
            .count();
        assert_eq!(dones, 1);
    }

    #[test]
    fn existing_index_is_reused_by_a_new_state() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);

        // Nouvel état, registre absent : l'index sur disque est réutilisé instantanément.
        std::fs::remove_file(env.data.join(REGISTRY_FILE)).expect("rm registry");
        let fresh = AppState::new(env.data.clone());
        let collector = Arc::new(Collector::default());
        let info = fresh.open_mailbox(&path, collector.clone()).expect("open");
        assert_eq!(info.status, MailboxStatus::Ready);
        assert_eq!(info.message_count, 30);
        assert_eq!(info.labels, ready.labels);
        assert!(collector.progress().is_empty());
    }

    #[test]
    fn registry_restores_ready_missing_and_stale() {
        let env = env();
        let ready_path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let missing_path = copy_fixture(&env, "crlf.mbox");
        let stale_path = copy_fixture(&env, "dates.mbox");
        let mut ids = HashMap::new();
        for p in [&ready_path, &missing_path, &stale_path] {
            let (info, _) = open_ready(&env, p);
            ids.insert(p.clone(), info.id);
        }
        std::fs::remove_file(&missing_path).expect("rm");
        let mut data = std::fs::read(&stale_path).expect("read");
        data.extend_from_slice(b"\nFrom a@b Mon Jan  8 09:15:00 2024\nSubject: new\n\nhello\n");
        std::fs::write(&stale_path, data).expect("write");

        let restored = AppState::load(env.data.clone());
        let list = restored.list();
        assert_eq!(list.len(), 3);
        let status_of = |p: &Path| {
            list.iter()
                .find(|m| Some(&m.id) == ids.get(p))
                .map(|m| (m.status, m.message_count))
                .expect("mailbox")
        };
        assert_eq!(status_of(&ready_path), (MailboxStatus::Ready, 30));
        assert_eq!(status_of(&missing_path).0, MailboxStatus::Missing);
        assert_eq!(status_of(&stale_path).0, MailboxStatus::Stale);
        let ready_id = AppState::mailbox_id_for(&ready_path);
        assert_eq!(
            restored
                .search(&ready_id, "", 0, 50, None)
                .expect("search")
                .total,
            30
        );

        // Réouvrir un chemin obsolète relance l'indexation.
        let collector = Arc::new(Collector::default());
        let info = restored
            .open_mailbox(&stale_path, collector.clone())
            .expect("open stale");
        assert_eq!(info.status, MailboxStatus::Indexing);
        let ready = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(ready.message_count, 4);
    }

    #[test]
    fn corrupt_registry_is_ignored() {
        let env = env();
        std::fs::create_dir_all(&env.data).expect("mkdir");
        std::fs::write(env.data.join(REGISTRY_FILE), b"{not json").expect("write");
        assert!(AppState::load(env.data.clone()).list().is_empty());
    }

    #[test]
    fn interrupted_index_without_meta_is_stale() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        std::fs::remove_file(env.state.index_dir(&ready.id).join(META_FILE)).expect("rm meta");
        let restored = AppState::load(env.data.clone());
        let info = restored.list().pop().expect("mailbox");
        assert_eq!(info.status, MailboxStatus::Stale);
        assert_eq!(info.status_message.as_deref(), Some(MSG_INCOMPLETE));
        assert!(restored.search(&info.id, "", 0, 10, None).is_err());
    }

    #[test]
    fn remove_forgets_mailbox_and_deletes_index() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let dir = env.state.index_dir(&ready.id);
        assert!(dir.is_dir());
        env.state.remove(&ready.id).expect("remove");
        assert!(!dir.exists());
        assert!(env.state.list().is_empty());
        assert!(AppState::load(env.data.clone()).list().is_empty());
        assert!(matches!(
            env.state.remove(&ready.id),
            Err(AppError::MailboxNotFound(_))
        ));
        assert!(matches!(
            env.state.search(&ready.id, "", 0, 10, None),
            Err(AppError::MailboxNotFound(_))
        ));
    }

    #[test]
    fn remove_during_indexing_cancels_and_cleans_up() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 20_000);
        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .open_mailbox(&path, collector.clone())
            .expect("open");
        env.state.remove(&info.id).expect("remove");
        assert!(!env.state.index_dir(&info.id).exists());
        assert!(env.state.list().is_empty());
        // Le job remplacé n'émet pas de mailbox-updated pour une mailbox retirée.
        assert_eq!(collector.mailbox_events(), 0);
    }

    #[test]
    fn cancel_marks_mailbox_cancelled_and_is_idempotent() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 20_000);
        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .open_mailbox(&path, collector.clone())
            .expect("open");
        env.state.cancel(&info.id).expect("cancel");
        env.state.cancel(&info.id).expect("cancel again");
        let done = collector.wait_mailbox(|m| m.status != MailboxStatus::Indexing);
        // Selon la vitesse, l'indexation a pu se terminer avant l'annulation.
        if done.status == MailboxStatus::Error {
            assert_eq!(done.status_message.as_deref(), Some(MSG_CANCELLED));
            assert!(!env.state.index_dir(&info.id).exists());
        } else {
            assert_eq!(done.status, MailboxStatus::Ready);
        }
        env.state.cancel(&info.id).expect("cancel after end");
        assert!(matches!(
            env.state.cancel("unknown"),
            Err(AppError::MailboxNotFound(_))
        ));
    }

    #[test]
    fn reindex_rebuilds_and_handles_modified_and_missing_files() {
        let env = env();
        let path = copy_fixture(&env, "dates.mbox");
        let (ready, _) = open_ready(&env, &path);
        assert_eq!(ready.message_count, 3);
        let mut data = std::fs::read(&path).expect("read");
        data.extend_from_slice(b"\nFrom a@b Mon Jan  8 09:15:00 2024\nSubject: new\n\nhello\n");
        std::fs::write(&path, data).expect("write");

        // Message relu dans un fichier modifié → erreur explicite (positions obsolètes).
        assert!(env.state.get_message(&ready.id, 0).is_err());

        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .reindex(&ready.id, collector.clone())
            .expect("reindex");
        assert_eq!(info.status, MailboxStatus::Indexing);
        let again = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(again.message_count, 4);

        std::fs::remove_file(&path).expect("rm");
        let collector = Arc::new(Collector::default());
        assert!(env.state.reindex(&ready.id, collector.clone()).is_err());
        assert_eq!(
            env.state.list().pop().map(|m| m.status),
            Some(MailboxStatus::Missing)
        );
    }

    #[test]
    fn reindex_while_indexing_supersedes_previous_job() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 5_000);
        let collector = Arc::new(Collector::default());
        let info = env
            .state
            .open_mailbox(&path, collector.clone())
            .expect("open");
        env.state
            .reindex(&info.id, collector.clone())
            .expect("reindex");
        let ready = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(ready.message_count, 5_000);
        assert_eq!(collector.mailbox_events(), 1, "seul le job courant publie");
        assert_eq!(
            env.state.search(&info.id, "", 0, 0, None).expect("search").total,
            5_000
        );
    }

    #[test]
    fn open_rejects_missing_path_and_directories() {
        let env = env();
        let collector: Arc<dyn Emitter> = Arc::new(NoopEmitter);
        assert!(matches!(
            env.state
                .open_mailbox(&env.work.join("absent.mbox"), collector.clone()),
            Err(AppError::Io(_))
        ));
        assert!(env.state.open_mailbox(&env.work, collector).is_err());
    }

    #[test]
    fn search_get_message_attachment_and_suggest() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.as_str();

        let all = env.state.search(id, "", 0, 1000, None).expect("all");
        assert_eq!(all.total, 30);
        assert_eq!(all.items.len(), 30);
        // Tri par défaut : date décroissante.
        assert!(all.items.windows(2).all(|w| w[0].date >= w[1].date));

        let resp = env
            .state
            .search(id, "has:attachment filename:pdf", 0, 50, None)
            .expect("search");
        assert_eq!(resp.total, 4);

        let atlas = env
            .state
            .search(id, "from:alice budget", 0, 50, Some(SortOrder::DateAsc))
            .expect("search");
        assert!(atlas.total >= 1);

        let detail = env.state.get_message(id, 2).expect("message 2");
        assert_eq!(detail.summary.id, 2);
        assert_eq!(detail.attachments.len(), 1);
        assert!(detail.headers.iter().any(|h| h.name == "Subject"));
        assert!(detail.text_body.as_deref().is_some_and(|b| b.contains("From my side")));
        assert_eq!(detail.thread.len(), 4);
        assert!(detail.thread.iter().any(|m| m.id == 2));

        let (attachment, bytes) = env.state.attachment(id, 2, 0).expect("attachment");
        assert_eq!(attachment.filename.as_deref(), Some("budget-atlas-2024.pdf"));
        assert!(bytes.starts_with(b"%PDF"));
        assert!(matches!(
            env.state.attachment(id, 2, 5),
            Err(AppError::AttachmentNotFound(5))
        ));

        let dest = env.work.join("out.pdf");
        env.state.save_attachment(id, 2, 0, &dest).expect("save");
        assert_eq!(std::fs::read(&dest).expect("read"), bytes);
        // Aucun fichier temporaire résiduel.
        let leftovers = std::fs::read_dir(&env.work)
            .expect("ls")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);

        let temp = env.state.write_attachment_to_temp(id, 2, 0).expect("temp");
        assert!(temp.starts_with(env.state.attachments_temp_dir()));
        assert_eq!(
            temp.file_name().and_then(|n| n.to_str()),
            Some("budget-atlas-2024.pdf")
        );
        env.state.cleanup_temp();
        assert!(!env.state.attachments_temp_dir().exists());

        let raw = env.state.raw_message(id, 2).expect("raw");
        assert!(raw.starts_with("From "));
        assert!(raw.contains(">From my side"));

        assert!(matches!(
            env.state.get_message(id, 999),
            Err(AppError::MessageNotFound(999))
        ));

        let suggestions = env.state.suggest(id, "").expect("suggest");
        assert!(!suggestions.is_empty() && suggestions.len() <= SUGGEST_LIMIT);
        let alice = env.state.suggest(id, "ali").expect("suggest");
        assert!(alice.iter().all(|s| s.value.starts_with("ali")));
        assert!(!alice.is_empty());
    }

    #[test]
    fn inline_images_become_data_urls() {
        let env = env();
        let path = copy_fixture(&env, "multipart-nested.mbox");
        let (ready, _) = open_ready(&env, &path);
        let detail = env.state.get_message(&ready.id, 0).expect("message");
        assert_eq!(detail.inline_images.len(), 1, "{:?}", detail.attachments);
        let image = &detail.inline_images[0];
        assert_eq!(image.mime_type, "image/png");
        assert!(image.data_url.starts_with("data:image/png;base64,"));
        assert!(!image.content_id.contains('<'));
        assert!(detail.html_body.is_some());
    }

    #[test]
    fn search_limit_is_capped() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 500);
        let (ready, _) = open_ready(&env, &path);
        let resp = env
            .state
            .search(&ready.id, "", 0, 10_000, None)
            .expect("search");
        assert_eq!(resp.total, 500);
        assert_eq!(resp.items.len(), MAX_SEARCH_LIMIT);
    }

    #[test]
    fn sanitize_filename_blocks_traversal_and_reserved_names() {
        assert_eq!(sanitize_filename(Some("../../etc/passwd"), "", 0), "passwd");
        assert_eq!(sanitize_filename(Some(r"..\..\win.ini"), "", 0), "win.ini");
        assert_eq!(sanitize_filename(Some(".."), "application/pdf", 0), "piece-jointe-1.pdf");
        assert_eq!(sanitize_filename(None, "image/png", 2), "piece-jointe-3.png");
        assert_eq!(sanitize_filename(Some("a\u{0}b\nc:d?.txt"), "", 0), "a_b_c_d_.txt");
        assert_eq!(sanitize_filename(Some("CON.txt"), "", 0), "_CON.txt");
        assert_eq!(sanitize_filename(Some("com1"), "", 0), "_com1");
        assert_eq!(sanitize_filename(Some("  report.pdf. "), "", 0), "report.pdf");
        let long = format!("{}.pdf", "é".repeat(300));
        let cut = sanitize_filename(Some(&long), "", 0);
        assert!(cut.len() <= MAX_FILENAME_BYTES && cut.ends_with(".pdf"));
    }

    #[test]
    fn dangerous_extensions_are_detected() {
        for name in ["setup.exe", "facture.pdf.EXE", "x.command", "a.js", "b.app", "run.sh."] {
            assert!(is_dangerous_filename(name), "{name}");
        }
        for name in ["facture.pdf", "photo.jpg", "notes", "archive.zip"] {
            assert!(!is_dangerous_filename(name), "{name}");
        }
    }

    #[test]
    fn write_atomic_replaces_existing_file() {
        let env = env();
        let dest = env.work.join("f.bin");
        write_atomic(&dest, b"one").expect("write");
        write_atomic(&dest, b"two").expect("write");
        assert_eq!(std::fs::read(&dest).expect("read"), b"two");
        assert!(write_atomic(&env.work.join("absent-dir").join("f"), b"x").is_err());
    }

    fn write_synthetic(path: &Path, n: usize) {
        let mut out = String::new();
        for i in 0..n {
            out.push_str(&format!(
                "From s{i}@example.com Mon Jan  8 09:15:00 2024\n\
                 From: Sender {i} <s{i}@example.com>\n\
                 Subject: Message {i}\n\
                 Date: Mon, 8 Jan 2024 09:15:00 +0000\n\
                 \n\
                 Corps {i}.\n\n"
            ));
        }
        std::fs::write(path, out).expect("write");
    }
}
