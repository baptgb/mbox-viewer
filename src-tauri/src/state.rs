//! État applicatif partagé : registre des mailboxes, index ouverts, jobs d'indexation.
//!
//! Persistance : `app_data_dir/mailboxes.json` (liste de `MailboxMeta`),
//! `app_data_dir/indexes/<id>/` (index tantivy + `mailbox-meta.json`) et
//! `app_data_dir/annotations/<id>.json` (tags et dossiers virtuels, voir [`crate::annotations`]).
//! `mailbox_id` = 16 premiers hex de blake3(chemin canonique).
//!
//! Toutes les opérations sont utilisables sans runtime Tauri : les événements passent par le
//! trait [`Emitter`] (implémenté par `AppHandle` dans `commands`, par un collecteur en test).
//! `AppState` est un handle peu coûteux à cloner (état partagé derrière des `Arc`) : les
//! commandes le clonent pour travailler dans `spawn_blocking`, les jobs d'indexation dans
//! leur propre thread.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::annotations::{
    ANNOTATIONS_DIR, AnnotationStore, AnnotationsView, FOLDER_ADD_CAP, REMOVED_ANNOTATIONS_DIR,
};
use crate::commands::{InlineImage, MessageDetail};
use crate::error::{AppError, Result};
use crate::index::indexer::{IndexingPhase, IndexingProgress, index_mailbox, read_meta};
use crate::index::schema::INDEX_FORMAT_VERSION;
use crate::index::{
    LabelCount, MAX_SEARCH_LIMIT, MailboxIndex, MatchingKeys, MessageSummary, SearchOptions,
    SearchResponse, SortOrder, Suggestion,
};
use crate::mbox::{
    Attachment, MAX_MESSAGE_BYTES, attachment_bytes, attachments_bytes, list_attachments,
    parse_message, read_message_at,
};

/// Version de l'application (informative dans les métadonnées ; la compatibilité d'un index
/// est décidée par [`INDEX_FORMAT_VERSION`]).
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Nombre maximal de suggestions d'expéditeurs.
pub const SUGGEST_LIMIT: usize = 10;
/// Nombre maximal de messages du fil renvoyés avec un message.
pub const THREAD_LIMIT: usize = 200;
/// Taille maximale d'une image inline encodée en data URL.
pub const INLINE_IMAGE_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Nombre maximal d'images inline renvoyées avec un message.
pub const INLINE_IMAGES_MAX_COUNT: usize = 200;
/// Budget total (octets décodés) des images inline renvoyées avec un message.
pub const INLINE_IMAGES_TOTAL_MAX_BYTES: usize = 20 * 1024 * 1024;
/// Taille maximale (octets) de `text_body` et de `html_body` renvoyés par `get_message` ;
/// au-delà, le corps est coupé et se termine par [`TRUNCATION_MARKER`].
pub const MAX_DISPLAYED_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Taille maximale d'un message tronqué (plus de [`MAX_MESSAGE_BYTES`]) dont `get_message` liste
/// les pièces jointes sur le message entier (LC-2) ; au-delà, seules celles des 64 premiers Mio
/// sont listées (`MessageDetail.truncated` le signale).
pub const MAX_ATTACHMENT_SCAN_BYTES: u64 = 256 * 1024 * 1024;
/// Marqueur ajouté à un corps coupé (texte brut ; paragraphe `<p>` dans le HTML).
pub const TRUNCATION_MARKER: &str = "[… contenu tronqué …]";
/// Verrou exclusif du dossier de données (une seule instance de l'application).
pub const INSTANCE_LOCK_FILE: &str = ".lock";
/// Nombre maximal d'indexations simultanées (CONC-5) : chacune utilise le pool rayon, un
/// writer tantivy de 256 Mio et des lots de 64 Mio. Les suivantes attendent en phase
/// `queued` (annulables pendant l'attente).
pub const MAX_CONCURRENT_INDEXING: usize = 2;

const REGISTRY_FILE: &str = "mailboxes.json";
const INDEXES_DIR: &str = "indexes";
/// Suffixe du dossier où un index est construit avant de remplacer l'index courant.
const STAGING_SUFFIX: &str = ".staging";
/// Suffixe de l'ancien index pendant son remplacement.
const OLD_SUFFIX: &str = ".old";
const TEMP_SUBDIR: &str = "mbox-viewer-attachments";
/// Nombre maximal de dossiers essayés pour écrire une pièce jointe à ouvrir.
const TEMP_SLOTS: usize = 32;
/// Application inscrite dans l'attribut de quarantaine macOS.
#[cfg(target_os = "macos")]
const QUARANTINE_AGENT: &str = "Mbox Viewer";

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MSG_CANCELLED: &str = "Indexation annulée";
const MSG_MISSING: &str = "Fichier introuvable";
const MSG_MODIFIED: &str = "Fichier modifié depuis l'indexation";
const MSG_INCOMPLETE: &str = "Indexation incomplète";
const MSG_OLD_FORMAT: &str = "Format d'index obsolète";
const MSG_UNREADABLE_INDEX: &str = "Index illisible";
const MSG_INTERNAL: &str = "Erreur interne pendant l'indexation";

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
    /// Renseigné pendant une indexation : statut `indexing`, ou `ready` lors de la
    /// réindexation d'un index encore valide (l'ancien index reste consultable jusqu'au
    /// remplacement).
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
    /// Version de l'application qui a construit l'index (informatif).
    pub app_version: String,
    /// [`INDEX_FORMAT_VERSION`] de l'index (absent = 0 : index antérieur à la v0.2).
    #[serde(default)]
    pub index_format: u32,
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

/// File d'attente globale des jobs d'indexation : au plus [`MAX_CONCURRENT_INDEXING`]
/// simultanés, servis dans l'ordre d'arrivée (tickets, LC-3). Attente sur variable de
/// condition (pas de polling), réveillée par la libération d'une place ou par
/// [`IndexingQueue::wake`] après une annulation ; un ticket annulé quitte la file sans la bloquer.
/// Ordre de verrouillage : le verrou de la file n'est jamais tenu en prenant un autre verrou.
#[derive(Default)]
struct IndexingQueue {
    state: Mutex<QueueState>,
    changed: Condvar,
}

#[derive(Default)]
struct QueueState {
    /// Jobs en cours (places occupées).
    running: usize,
    /// Prochain ticket attribué.
    next_ticket: u64,
    /// Tickets en attente, dans l'ordre d'arrivée.
    waiting: VecDeque<u64>,
}

impl QueueState {
    fn has_free_slot(&self) -> bool {
        self.running < MAX_CONCURRENT_INDEXING
    }
}

/// Place obtenue dans [`IndexingQueue`], rendue à la destruction.
struct QueuePermit {
    queue: Arc<IndexingQueue>,
}

impl IndexingQueue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Un nouveau job devrait-il attendre (places occupées ou jobs déjà en attente) ?
    fn is_full(&self) -> bool {
        let state = self.lock();
        !state.has_free_slot() || !state.waiting.is_empty()
    }

    /// Obtient une place, en attendant son tour si besoin ; `on_wait` est appelé (sans verrou
    /// tenu) avant de commencer à attendre. `None` si `cancel` est (ou devient) positionné.
    fn acquire(self: &Arc<Self>, cancel: &AtomicBool, on_wait: impl FnOnce()) -> Option<QueuePermit> {
        let ticket = {
            let mut state = self.lock();
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            if state.has_free_slot() && state.waiting.is_empty() {
                state.running += 1;
                return Some(QueuePermit { queue: Arc::clone(self) });
            }
            let ticket = state.next_ticket;
            state.next_ticket += 1;
            state.waiting.push_back(ticket);
            ticket
        };
        on_wait();
        let mut state = self.lock();
        loop {
            if cancel.load(Ordering::SeqCst) {
                state.waiting.retain(|t| *t != ticket);
                // Ce ticket était peut-être en tête : le suivant peut passer.
                self.changed.notify_all();
                return None;
            }
            if state.has_free_slot() && state.waiting.front() == Some(&ticket) {
                state.waiting.pop_front();
                state.running += 1;
                // Une autre place peut être libre pour le ticket suivant.
                self.changed.notify_all();
                return Some(QueuePermit { queue: Arc::clone(self) });
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Réveille les jobs en attente (à appeler après avoir positionné un jeton d'annulation :
    /// le verrou pris ici garantit qu'aucun réveil n'est perdu).
    fn wake(&self) {
        let _state = self.lock();
        self.changed.notify_all();
    }
}

impl Drop for QueuePermit {
    fn drop(&mut self) {
        let mut state = self.queue.lock();
        state.running = state.running.saturating_sub(1);
        self.queue.changed.notify_all();
    }
}

/// Substitutions d'index en cours (fin d'une réindexation, R5) : l'entrée est détachée de
/// l'ancien index le temps de déplacer le nouveau en place et de l'ouvrir. Les lectures de
/// l'index courant ([`AppState::get_index`], annotations) attendent la fin de la substitution
/// au lieu d'échouer avec « mailbox non prête ». Ordre de verrouillage : `promotions` →
/// `mailboxes` (jamais l'inverse).
#[derive(Default)]
struct IndexPromotions {
    state: Mutex<PromotionState>,
    changed: Condvar,
}

#[derive(Default)]
struct PromotionState {
    /// Mailboxes dont l'index est en cours de substitution.
    pending: HashSet<String>,
    /// Lectures en attente d'une substitution (observabilité et tests).
    waiters: usize,
}

impl IndexPromotions {
    fn lock(&self) -> MutexGuard<'_, PromotionState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Verrou de l'état, une fois terminée toute substitution en cours pour `mailbox_id`.
    fn wait_idle(&self, mailbox_id: &str) -> MutexGuard<'_, PromotionState> {
        let mut state = self.lock();
        if state.pending.contains(mailbox_id) {
            state.waiters += 1;
            self.changed.notify_all();
            while state.pending.contains(mailbox_id) {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            state.waiters -= 1;
        }
        state
    }
}

/// Substitution en cours, terminée (et les lectures réveillées) à la destruction.
struct PromotionGuard {
    promotions: Arc<IndexPromotions>,
    mailbox_id: String,
}

impl Drop for PromotionGuard {
    fn drop(&mut self) {
        let mut state = self.promotions.lock();
        state.pending.remove(&self.mailbox_id);
        self.promotions.changed.notify_all();
    }
}

/// Annotations chargées d'une mailbox et index pour lequel leurs clés sont résolues.
struct AnnotationSlot {
    store: AnnotationStore,
    /// Index pour lequel `store` est résolu (faible : n'empêche pas sa fermeture).
    resolved_for: Option<Weak<MailboxIndex>>,
    /// Mailbox retirée : plus aucune lecture ni écriture.
    removed: bool,
}

type AnnotationSlots = HashMap<String, Arc<Mutex<AnnotationSlot>>>;

#[derive(Default, Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub mailboxes: Arc<Mutex<HashMap<String, MailboxEntry>>>,
    /// Dossier temporaire des pièces jointes ouvertes (vide → dossier temporaire système).
    temp_dir: PathBuf,
    /// Un verrou par mailbox, tenu pendant toute opération qui écrit/supprime son index.
    job_locks: Arc<Mutex<JobLocks>>,
    /// Destinataire des changements de statut spontanés (fichier modifié ou disparu détecté
    /// en lisant un message), hors de toute commande qui fournit son propre émetteur.
    status_emitter: Arc<OnceLock<Arc<dyn Emitter>>>,
    /// `true` si `mailboxes.json` a été lu et analysé avec succès par [`AppState::load`].
    registry_loaded: Arc<AtomicBool>,
    /// Annotations par mailbox, chargées à la première utilisation. Ordre de verrouillage :
    /// `annotations` → `mailboxes` autorisé (jamais l'inverse) ; aucun `AnnotationSlot` n'est
    /// verrouillé pendant que `mailboxes` ou `annotations` est tenu.
    annotations: Arc<Mutex<AnnotationSlots>>,
    /// File des jobs d'indexation (au plus [`MAX_CONCURRENT_INDEXING`] simultanés).
    indexing_queue: Arc<IndexingQueue>,
    /// Substitutions d'index en cours (voir [`IndexPromotions`]).
    promotions: Arc<IndexPromotions>,
}

impl AppState {
    /// État vide (aucune lecture disque). Voir [`AppState::load`] pour restaurer le registre.
    pub fn new(data_dir: PathBuf) -> Self {
        AppState {
            data_dir,
            mailboxes: Arc::new(Mutex::new(HashMap::new())),
            temp_dir: std::env::temp_dir().join(TEMP_SUBDIR),
            job_locks: Arc::new(Mutex::new(HashMap::new())),
            status_emitter: Arc::new(OnceLock::new()),
            registry_loaded: Arc::new(AtomicBool::new(false)),
            annotations: Arc::new(Mutex::new(HashMap::new())),
            indexing_queue: Arc::new(IndexingQueue::default()),
            promotions: Arc::new(IndexPromotions::default()),
        }
    }

    /// Définit (une seule fois) l'émetteur des changements de statut spontanés.
    pub fn set_status_emitter(&self, emitter: Arc<dyn Emitter>) {
        if self.status_emitter.set(emitter).is_err() {
            log::warn!("émetteur de statut déjà défini");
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

    /// Dossier où l'index est construit avant de remplacer [`AppState::index_dir`].
    fn staging_dir(&self, mailbox_id: &str) -> PathBuf {
        self.data_dir
            .join(INDEXES_DIR)
            .join(format!("{mailbox_id}{STAGING_SUFFIX}"))
    }

    /// Supprime les dossiers de `indexes/` et les fichiers de `annotations/` qui n'appartiennent
    /// à aucune mailbox enregistrée (mailbox retirée dont la suppression a échoué, index en
    /// construction ou remplacé lors d'un arrêt brutal). À n'appeler qu'au démarrage, l'instance tenant le verrou du dossier
    /// de données et aucun job ne tournant encore.
    /// Sans effet si `mailboxes.json` n'a pas pu être lu (absent ou illisible) : on ne
    /// supprime jamais des index sur la foi d'un registre inconnu.
    pub fn cleanup_orphan_indexes(&self) {
        if !self.registry_loaded.load(Ordering::SeqCst) {
            return;
        }
        let known: HashSet<String> = self.lock_map().keys().cloned().collect();
        self.cleanup_orphan_index_dirs(&known);
        self.cleanup_orphan_annotations(&known);
    }

    fn cleanup_orphan_index_dirs(&self, known: &HashSet<String>) {
        let root = self.data_dir.join(INDEXES_DIR);
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                log::warn!("lecture de {} impossible : {e}", root.display());
                return;
            }
        };
        for entry in entries.filter_map(std::result::Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if known.contains(&name) {
                continue;
            }
            let path = entry.path();
            log::info!("suppression de l'index orphelin {}", path.display());
            let removed = if path.is_dir() {
                remove_dir_if_exists(&path)
            } else {
                std::fs::remove_file(&path).map_err(AppError::from)
            };
            if let Err(e) = removed {
                log::warn!("suppression de {} impossible : {e}", path.display());
            }
        }
    }

    /// Supprime de `annotations/` les fichiers d'une mailbox inconnue (sauvegardes `.bak-*`
    /// comprises) et les fichiers temporaires laissés par un arrêt brutal.
    fn cleanup_orphan_annotations(&self, known: &HashSet<String>) {
        let root = self.data_dir.join(ANNOTATIONS_DIR);
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                log::warn!("lecture de {} impossible : {e}", root.display());
                return;
            }
        };
        for entry in entries.filter_map(std::result::Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let leftover_tmp = name.starts_with('.') && name.ends_with(".tmp");
            let owner = name.split('.').next().unwrap_or_default();
            let orphan = is_valid_mailbox_id(owner) && !known.contains(owner);
            if !(leftover_tmp || orphan) || !entry.path().is_file() {
                continue;
            }
            log::info!("suppression des annotations orphelines {}", entry.path().display());
            if let Err(e) = std::fs::remove_file(entry.path()) {
                log::warn!("suppression de {} impossible : {e}", entry.path().display());
            }
        }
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

        if !map.contains_key(&id) {
            self.adopt_annotations(&map, &id, size, mtime);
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
                self.start_job(&mut map, &id, &canonical, size, mtime, emitter, false)?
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
            self.signal_cancel(cancel);
        }
        let signature = (entry.info.size_bytes, entry.info.modified_at);
        drop(entry);
        let lock = self.job_lock(mailbox_id);
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        for dir in [self.index_dir(mailbox_id), self.staging_dir(mailbox_id)] {
            // Sous Windows, un index encore ouvert par une recherche en cours ne peut pas être
            // supprimé : la mailbox est tout de même oubliée, et le dossier restant (orphelin)
            // est supprimé au prochain démarrage (`cleanup_orphan_indexes`).
            if let Err(e) = remove_dir_if_exists(&dir) {
                log::warn!(
                    "suppression de {} impossible ({e}) : reportée au prochain démarrage",
                    dir.display()
                );
            }
        }
        self.remove_annotations(mailbox_id, signature);
        log::info!("mailbox {mailbox_id} retirée");
        Ok(())
    }

    /// Oublie les annotations d'une mailbox retirée et met leur fichier de côté
    /// (`annotations/removed/<id>.<taille>.<mtime>.json`, `signature` = taille et date de
    /// modification du fichier mbox) au lieu de le supprimer : retirer une entrée `missing`
    /// après avoir déplacé l'archive ne détruit pas les tags et dossiers (ANN-R2). Repris par
    /// [`AppState::adopt_annotations`] si un fichier de même signature est rouvert.
    fn remove_annotations(&self, mailbox_id: &str, signature: (u64, i64)) {
        let slot = self.lock_annotations().remove(mailbox_id);
        // Verrou du slot tenu jusqu'au déplacement : aucune écriture concurrente ne recrée le
        // fichier.
        let _guard = slot.as_ref().map(|slot| {
            let mut guard = lock_slot(slot);
            guard.removed = true;
            guard
        });
        let path = self.annotations_path(mailbox_id);
        if !path.is_file() {
            return;
        }
        let dest = self.removed_annotations_dir().join(format!(
            "{mailbox_id}.{}.{}.json",
            signature.0, signature.1
        ));
        let moved = std::fs::create_dir_all(self.removed_annotations_dir())
            .and_then(|()| std::fs::rename(&path, &dest));
        match moved {
            Ok(()) => log::info!("annotations de {mailbox_id} mises de côté : {}", dest.display()),
            Err(e) => {
                log::warn!("mise de côté de {} impossible ({e}) : suppression", path.display());
                if let Err(e) = std::fs::remove_file(&path) {
                    log::warn!("suppression de {} impossible : {e}", path.display());
                }
            }
        }
    }

    fn removed_annotations_dir(&self) -> PathBuf {
        self.data_dir.join(ANNOTATIONS_DIR).join(REMOVED_ANNOTATIONS_DIR)
    }

    /// Nouvelle mailbox sans annotations : reprend celles d'un fichier déplacé ou renommé
    /// (ANN-R2), reconnu à sa signature (taille et date de modification, conservées par un
    /// déplacement) : d'abord une mailbox enregistrée introuvable (`missing`), dont le fichier
    /// d'annotations est copié (elle garde le sien) ; sinon les annotations mises de côté par le
    /// retrait d'une mailbox (la plus récente), déplacées. Les clés (`mid:`, `h:`) ne dépendent
    /// pas du chemin. Échec journalisé, sans effet sur l'ouverture.
    fn adopt_annotations(&self, map: &HashMap<String, MailboxEntry>, id: &str, size: u64, mtime: i64) {
        let target = self.annotations_path(id);
        if target.exists() {
            return;
        }
        let mut moved_from: Vec<&str> = map
            .values()
            .filter(|e| {
                e.info.status == MailboxStatus::Missing
                    && e.info.id != id
                    && e.info.size_bytes == size
                    && e.info.modified_at == mtime
            })
            .map(|e| e.info.id.as_str())
            .collect();
        moved_from.sort_unstable();
        for source_id in moved_from {
            let source = self.annotations_path(source_id);
            let bytes = match std::fs::read(&source) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    log::warn!("lecture de {} impossible : {e}", source.display());
                    continue;
                }
            };
            // Date de modification d'origine conservée : elle date la dernière annotation
            // (migration des clés de position, voir `migrate_legacy_position_keys`).
            let source_mtime = std::fs::metadata(&source).and_then(|m| m.modified()).ok();
            let copied = target
                .parent()
                .map_or(Ok(()), |dir| std::fs::create_dir_all(dir).map_err(AppError::from))
                .and_then(|()| write_atomic(&target, &bytes));
            if let (Ok(()), Some(time)) = (&copied, source_mtime) {
                let kept = std::fs::File::options()
                    .write(true)
                    .open(&target)
                    .and_then(|file| file.set_modified(time));
                if let Err(e) = kept {
                    log::debug!("date de {} non conservée : {e}", target.display());
                }
            }
            match copied {
                Ok(()) => log::info!("annotations de {source_id} (fichier introuvable) reprises par {id}"),
                Err(e) => log::warn!("reprise des annotations de {source_id} impossible : {e}"),
            }
            return;
        }

        let suffix = format!(".{size}.{mtime}.json");
        let Ok(entries) = std::fs::read_dir(self.removed_annotations_dir()) else {
            return;
        };
        let latest = entries
            .filter_map(std::result::Result::ok)
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(&suffix).is_some_and(is_valid_mailbox_id)
                    && entry.path().is_file()
            })
            .max_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok());
        if let Some(entry) = latest {
            let source = entry.path();
            let restored = target
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::rename(&source, &target));
            match restored {
                Ok(()) => log::info!("annotations mises de côté {} reprises par {id}", source.display()),
                Err(e) => log::warn!("reprise de {} impossible : {e}", source.display()),
            }
        }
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
            self.signal_cancel(&cancel);
        }
        // Un index encore valide (fichier inchangé) reste consultable pendant la reconstruction
        // et est conservé si celle-ci est annulée ou échoue.
        let keep_previous = entry.info.status == MailboxStatus::Ready
            && entry.index.is_some()
            && entry.info.size_bytes == size
            && entry.info.modified_at == mtime;
        if !keep_previous {
            entry.index = None;
        }
        let info = self.start_job(&mut map, mailbox_id, &path, size, mtime, emitter, keep_previous)?;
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
            self.signal_cancel(cancel);
        }
        Ok(())
    }

    /// Index ouvert d'une mailbox prête.
    /// Pendant la substitution qui termine une réindexation, attend le nouvel index.
    pub fn get_index(&self, mailbox_id: &str) -> Result<Arc<MailboxIndex>> {
        self.with_entry(mailbox_id, |entry| {
            entry.index.clone().ok_or_else(|| {
                AppError::Index(format!(
                    "la mailbox « {} » n'est pas prête ({})",
                    entry.info.name,
                    status_label(entry.info.status)
                ))
            })
        })
        .unwrap_or_else(|| Err(AppError::MailboxNotFound(mailbox_id.to_string())))
    }

    /// Applique `f` à l'entrée de la mailbox (`None` si inconnue), après la fin d'une
    /// éventuelle substitution d'index en cours (R5).
    fn with_entry<T>(&self, mailbox_id: &str, f: impl FnOnce(&MailboxEntry) -> T) -> Option<T> {
        let _idle = self.promotions.wait_idle(mailbox_id);
        let map = self.lock_map();
        map.get(mailbox_id).map(f)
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
        let mut parsed = crate::query::parse(query);
        let warnings = self.resolve_annotation_nodes(mailbox_id, &index, &mut parsed.root)?;
        let opts = SearchOptions {
            offset,
            limit: limit.min(MAX_SEARCH_LIMIT),
            sort: sort.unwrap_or_default(),
            with_snippets: true,
        };
        let mut response = index.search(&parsed, &opts)?;
        for warning in warnings {
            if !response.warnings.contains(&warning) {
                response.warnings.push(warning);
            }
        }
        self.decorate(mailbox_id, &index, response.items.iter_mut());
        Ok(response)
    }

    /// Suggestions d'expéditeurs (≤ 10).
    pub fn suggest(&self, mailbox_id: &str, prefix: &str) -> Result<Vec<Suggestion>> {
        self.get_index(mailbox_id)?
            .suggest_senders(prefix, SUGGEST_LIMIT)
    }

    // --------------------------------------------------------------- messages

    /// Octets bruts du message (enveloppe incluse), relus dans le fichier mbox.
    pub fn raw_bytes(&self, mailbox_id: &str, id: u64) -> Result<Vec<u8>> {
        self.raw_bytes_capped(mailbox_id, id, u64::MAX)
    }

    /// Comme [`AppState::raw_bytes`], limité aux `cap` premiers octets du message.
    fn raw_bytes_capped(&self, mailbox_id: &str, id: u64, cap: u64) -> Result<Vec<u8>> {
        let (index, path, size, mtime) = self.ready_mailbox(mailbox_id)?;
        let (offset, length) = index.location(id)?.ok_or(AppError::MessageNotFound(id))?;
        let length = length.min(cap);
        match file_signature(&path) {
            Ok(sig) if sig == (size, mtime) => {}
            Ok(sig) => {
                self.invalidate(mailbox_id, &index, MailboxStatus::Stale, Some(sig));
                return Err(AppError::Other(format!(
                    "{} a été modifié depuis l'indexation : réindexez la mailbox",
                    path.display()
                )));
            }
            Err(AppError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                self.invalidate(mailbox_id, &index, MailboxStatus::Missing, None);
                return Err(AppError::Io(e));
            }
            Err(e) => return Err(e),
        }
        read_message_at(&path, offset, length)
    }

    /// Fichier modifié (`Stale`, nouvelle signature) ou disparu (`Missing`) découvert en
    /// relisant un message : l'index (positions obsolètes) est retiré, un éventuel job en
    /// cours est abandonné, le registre est mis à jour et `mailbox-updated` émis.
    /// Sans effet si l'entrée a changé entre-temps (index différent de `index`).
    fn invalidate(
        &self,
        mailbox_id: &str,
        index: &Arc<MailboxIndex>,
        status: MailboxStatus,
        signature: Option<(u64, i64)>,
    ) {
        let info = {
            let mut map = self.lock_map();
            let Some(entry) = map.get_mut(mailbox_id) else {
                return;
            };
            if !entry.index.as_ref().is_some_and(|i| Arc::ptr_eq(i, index)) {
                return;
            }
            if let Some(cancel) = entry.cancel.take() {
                self.signal_cancel(&cancel);
            }
            entry.index = None;
            entry.info.status = status;
            entry.info.progress = None;
            entry.info.status_message = Some(
                match status {
                    MailboxStatus::Missing => MSG_MISSING,
                    _ => MSG_MODIFIED,
                }
                .to_string(),
            );
            if let Some((size, mtime)) = signature {
                entry.info.size_bytes = size;
                entry.info.modified_at = mtime;
            }
            let info = entry.info.clone();
            self.persist(&map);
            info
        };
        log::warn!("{} : {:?} ({})", info.path, info.status, mailbox_id);
        if let Some(emitter) = self.status_emitter.get() {
            emitter.emit_mailbox(&info);
        }
    }

    /// Source du message (UTF-8 lossy), enveloppe incluse.
    pub fn raw_message(&self, mailbox_id: &str, id: u64) -> Result<String> {
        let bytes = self.raw_bytes(mailbox_id, id)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Message complet pour le volet de lecture. Bornes (MBX-8) : seuls les
    /// [`MAX_MESSAGE_BYTES`] premiers octets du message sont lus et analysés, et `text_body` /
    /// `html_body` sont coupés à [`MAX_DISPLAYED_BODY_BYTES`] (marqueur [`TRUNCATION_MARKER`]).
    /// Message plus long : `truncated`, et pièces jointes listées sur le message entier (jusqu'à
    /// [`MAX_ATTACHMENT_SCAN_BYTES`]) pour qu'aucune ne soit invisible (LC-2).
    pub fn get_message(&self, mailbox_id: &str, id: u64) -> Result<MessageDetail> {
        let index = self.get_index(mailbox_id)?;
        let mut summary = index.summary(id)?.ok_or(AppError::MessageNotFound(id))?;
        let length = index.location(id)?.map_or(0, |(_, length)| length);
        let truncated = length > MAX_MESSAGE_BYTES as u64;
        let raw = self.raw_bytes_capped(mailbox_id, id, MAX_MESSAGE_BYTES as u64)?;
        let parsed = parse_message(&raw);
        let inline_images = inline_images(&raw, parsed.html_body.as_deref(), &parsed.attachments);
        let attachments = if truncated && length <= MAX_ATTACHMENT_SCAN_BYTES {
            let all = list_attachments(&self.raw_bytes(mailbox_id, id)?);
            // Mêmes règles que l'index (`is_real_attachment`) : images affichées dans le corps exclues.
            let real: Vec<&Attachment> = all.iter().filter(|a| !a.is_inline).collect();
            summary.attachment_count = u32::try_from(real.len()).unwrap_or(u32::MAX);
            summary.has_attachment = !real.is_empty();
            summary.attachment_names = real
                .iter()
                .filter_map(|a| a.filename.as_deref().map(str::trim).filter(|n| !n.is_empty()))
                .map(str::to_string)
                .collect();
            all
        } else {
            parsed.attachments
        };
        let mut thread = index.thread(&summary.thread_id, THREAD_LIMIT)?;
        self.decorate(
            mailbox_id,
            &index,
            std::iter::once(&mut summary).chain(thread.iter_mut()),
        );
        Ok(MessageDetail {
            summary,
            bcc: parsed.bcc,
            reply_to: parsed.reply_to,
            in_reply_to: parsed.in_reply_to,
            references: parsed.references,
            date_raw: parsed.date_raw,
            headers: parsed.headers,
            text_body: parsed
                .text_body
                .map(|text| truncate_text_body(text, MAX_DISPLAYED_BODY_BYTES)),
            html_body: parsed
                .html_body
                .map(|html| truncate_html_body(html, MAX_DISPLAYED_BODY_BYTES)),
            attachments,
            inline_images,
            thread,
            truncated,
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

    /// Enregistre une pièce jointe là où `choose(nom assaini)` l'indique (dialogue natif
    /// « Enregistrer sous » côté commande ; `None` = annulé → `Ok(None)`, rien n'est écrit).
    /// La pièce jointe est décodée avant `choose` (erreur sans dialogue si elle n'existe pas).
    /// Écriture atomique (temporaire puis rename) ; le fichier est marqué comme téléchargé
    /// (quarantaine macOS / Mark-of-the-Web Windows). Retourne le chemin écrit.
    pub fn save_attachment(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
        choose: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Result<Option<PathBuf>> {
        let (attachment, bytes) = self.attachment(mailbox_id, id, attachment_index)?;
        let name = sanitize_filename(
            attachment.filename.as_deref(),
            &attachment.mime_type,
            attachment_index,
        );
        let Some(dest) = choose(&name) else {
            return Ok(None);
        };
        write_atomic_with(&dest, &bytes, mark_downloaded_best_effort)?;
        Ok(Some(dest))
    }

    /// Écrit une pièce jointe dans le dossier temporaire de l'app et retourne son chemin.
    /// Refuse les types exécutables ou montables (à enregistrer explicitement plutôt
    /// qu'ouvrir) et les types qui demandent une confirmation (voir
    /// [`AppState::write_attachment_to_temp_confirmed`]).
    pub fn write_attachment_to_temp(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
    ) -> Result<PathBuf> {
        self.write_attachment_to_temp_confirmed(mailbox_id, id, attachment_index, |_| false)?
            .ok_or_else(|| {
                AppError::Other("ouverture de la pièce jointe non confirmée".to_string())
            })
    }

    /// Comme [`AppState::write_attachment_to_temp`], mais `confirm(nom)` est consulté pour
    /// les types à risque ([`AttachmentRisk::Confirm`] : archives, documents à macros, HTML…) ;
    /// `Ok(None)` si l'utilisateur refuse. Le fichier écrit est marqué comme téléchargé.
    /// Une pièce jointe déjà écrite à l'identique est réutilisée (pas de réécriture d'un
    /// fichier peut-être ouvert, et verrouillé sous Windows, par une autre application) ;
    /// si le fichier existant diffère, un autre dossier est utilisé.
    pub fn write_attachment_to_temp_confirmed(
        &self,
        mailbox_id: &str,
        id: u64,
        attachment_index: usize,
        confirm: impl FnOnce(&str) -> bool,
    ) -> Result<Option<PathBuf>> {
        let (attachment, bytes) = self.attachment(mailbox_id, id, attachment_index)?;
        let name = sanitize_filename(
            attachment.filename.as_deref(),
            &attachment.mime_type,
            attachment_index,
        );
        match attachment_risk(&name) {
            AttachmentRisk::Blocked => {
                return Err(AppError::Other(format!(
                    "Par sécurité, « {name} » ne peut pas être ouvert directement : enregistrez-le d'abord."
                )));
            }
            AttachmentRisk::Confirm if !confirm(&name) => return Ok(None),
            AttachmentRisk::Confirm | AttachmentRisk::Safe => {}
        }
        let safe_id: String = mailbox_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let base = format!("{safe_id}-{id}-{attachment_index}");
        for slot in 0..TEMP_SLOTS {
            let dir_name = if slot == 0 {
                base.clone()
            } else {
                format!("{base}-{slot}")
            };
            let dir = self.attachments_temp_dir().join(dir_name);
            let path = dir.join(&name);
            match same_content(&path, &bytes) {
                Ok(Some(true)) => return Ok(Some(path)),
                Ok(Some(false)) => continue,
                Ok(None) => {}
                Err(e) => {
                    log::debug!("{} illisible ({e}) : autre dossier", path.display());
                    continue;
                }
            }
            std::fs::create_dir_all(&dir)?;
            write_atomic_with(&path, &bytes, mark_downloaded_best_effort)?;
            return Ok(Some(path));
        }
        Err(AppError::Other(format!(
            "trop de versions différentes de « {name} » ouvertes : fermez-les ou redémarrez l'application"
        )))
    }

    // ----------------------------------------------------------- annotations

    /// Fichier d'annotations d'une mailbox (`annotations/<id>.json`).
    pub fn annotations_path(&self, mailbox_id: &str) -> PathBuf {
        AnnotationStore::path_for(&self.data_dir, mailbox_id)
    }

    /// Tags et dossiers de la mailbox. Mailbox prête : `count` = messages résolus dans l'index ;
    /// sinon nombre de clés annotées.
    pub fn get_annotations(&self, mailbox_id: &str) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| Ok(slot.store.view(mailbox_id)))
    }

    pub fn create_tag(&self, mailbox_id: &str, name: &str, color: u8) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.create_tag(name, color)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// `None` = champ inchangé.
    pub fn update_tag(
        &self,
        mailbox_id: &str,
        tag_id: &str,
        name: Option<&str>,
        color: Option<u8>,
    ) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.update_tag(tag_id, name, color)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Supprime le tag et le retire de tous les messages.
    pub fn delete_tag(&self, mailbox_id: &str, tag_id: &str) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.delete_tag(tag_id)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    pub fn create_folder(
        &self,
        mailbox_id: &str,
        name: &str,
        query: Option<&str>,
    ) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.create_folder(name, query)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    pub fn rename_folder(&self, mailbox_id: &str, folder_id: &str, name: &str) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.rename_folder(folder_id, name)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Supprime le dossier et le retire de tous les messages.
    pub fn delete_folder(&self, mailbox_id: &str, folder_id: &str) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, _| {
            slot.store.delete_folder(folder_id)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Applique `add` puis retire `remove` sur les messages `ids` (ids inconnus ignorés ; tag
    /// inconnu → erreur, rien n'est modifié). Mailbox prête requise.
    pub fn set_message_tags(
        &self,
        mailbox_id: &str,
        ids: &[u64],
        add: &[String],
        remove: &[String],
    ) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, index| {
            let index = self.ready_index(mailbox_id, index)?;
            let keys = unique_keys(index.keys_for_ids(ids)?);
            let added = slot.store.set_tags(&keys, add, remove)?;
            resolve_new_keys(slot, &index, &added)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Ajoute les messages `ids` au dossier (idempotent ; ids inconnus ignorés).
    pub fn add_to_folder(&self, mailbox_id: &str, folder_id: &str, ids: &[u64]) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, index| {
            let index = self.ready_index(mailbox_id, index)?;
            let keys = unique_keys(index.keys_for_ids(ids)?);
            let added = slot.store.add_to_folder(folder_id, &keys)?;
            resolve_new_keys(slot, &index, &added)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Retire les messages `ids` du dossier (idempotent).
    pub fn remove_from_folder(
        &self,
        mailbox_id: &str,
        folder_id: &str,
        ids: &[u64],
    ) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, index| {
            let index = self.ready_index(mailbox_id, index)?;
            let keys = unique_keys(index.keys_for_ids(ids)?);
            slot.store.remove_from_folder(folder_id, &keys)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Ajoute au dossier TOUS les messages correspondant à `query` (`tag:`/`folder:` compris).
    /// Plus de [`FOLDER_ADD_CAP`] résultats → erreur, rien n'est ajouté.
    pub fn add_search_to_folder(
        &self,
        mailbox_id: &str,
        folder_id: &str,
        query: &str,
    ) -> Result<AnnotationsView> {
        self.add_search_to_folder_capped(mailbox_id, folder_id, query, FOLDER_ADD_CAP)
    }

    fn add_search_to_folder_capped(
        &self,
        mailbox_id: &str,
        folder_id: &str,
        query: &str,
        cap: usize,
    ) -> Result<AnnotationsView> {
        self.with_annotations(mailbox_id, |slot, index| {
            let index = self.ready_index(mailbox_id, index)?;
            if slot.store.data().folders.iter().all(|f| f.id != folder_id) {
                return Err(AppError::Other(format!("Dossier introuvable : {folder_id}")));
            }
            let mut parsed = crate::query::parse(query);
            slot.store.resolve_query(&mut parsed.root);
            let pairs = match index.keys_matching(&parsed, cap)? {
                MatchingKeys::Found(pairs) => pairs,
                MatchingKeys::TooMany(total) => {
                    return Err(AppError::Other(format!(
                        "Trop de résultats ({}) pour un dossier (max {})",
                        group_thousands(total),
                        group_thousands(cap as u64)
                    )));
                }
            };
            let keys = unique_keys(pairs);
            let added = slot.store.add_to_folder(folder_id, &keys)?;
            resolve_new_keys(slot, &index, &added)?;
            Ok(slot.store.view(mailbox_id))
        })
    }

    /// Exécute `f` sur les annotations de la mailbox (chargées au besoin), résolues pour
    /// l'index courant s'il existe (passé à `f`).
    fn with_annotations<T>(
        &self,
        mailbox_id: &str,
        f: impl FnOnce(&mut AnnotationSlot, Option<Arc<MailboxIndex>>) -> Result<T>,
    ) -> Result<T> {
        let slot = self.annotation_slot(mailbox_id)?;
        let mut guard = lock_slot(&slot);
        // Vérifié verrou du slot tenu : un retrait concurrent ne peut plus être suivi d'une
        // écriture qui recréerait le fichier.
        let index = match self.with_entry(mailbox_id, |entry| entry.index.clone()) {
            Some(index) if !guard.removed => index,
            _ => {
                guard.removed = true;
                return Err(AppError::MailboxNotFound(mailbox_id.to_string()));
            }
        };
        match &index {
            Some(index) => self.ensure_resolved(mailbox_id, &mut guard, index)?,
            None => {
                guard.store.clear_resolution();
                guard.resolved_for = None;
            }
        }
        f(&mut guard, index)
    }

    /// Annotations de la mailbox (chargées depuis le disque à la première utilisation).
    /// Vérification de la mailbox et insertion sous le verrou de `annotations` : un retrait
    /// (`mailboxes` puis `annotations`, jamais imbriqués) ne peut pas laisser derrière lui un
    /// slot chargé avant la suppression du fichier.
    fn annotation_slot(&self, mailbox_id: &str) -> Result<Arc<Mutex<AnnotationSlot>>> {
        let mut slots = self.lock_annotations();
        if !self.lock_map().contains_key(mailbox_id) {
            return Err(AppError::MailboxNotFound(mailbox_id.to_string()));
        }
        let slot = slots.entry(mailbox_id.to_string()).or_insert_with(|| {
            Arc::new(Mutex::new(AnnotationSlot {
                store: AnnotationStore::load(self.annotations_path(mailbox_id)),
                resolved_for: None,
                removed: false,
            }))
        });
        Ok(Arc::clone(slot))
    }

    /// Index courant (déjà obtenu) ou erreur « mailbox non prête ».
    fn ready_index(&self, mailbox_id: &str, index: Option<Arc<MailboxIndex>>) -> Result<Arc<MailboxIndex>> {
        match index {
            Some(index) => Ok(index),
            None => self.get_index(mailbox_id),
        }
    }

    /// Remplace les `tag:` / `folder:` de la requête par les ids de leurs messages ; retourne
    /// les avertissements (noms inconnus).
    fn resolve_annotation_nodes(
        &self,
        mailbox_id: &str,
        index: &Arc<MailboxIndex>,
        root: &mut crate::query::Node,
    ) -> Result<Vec<String>> {
        if !contains_annotation_node(root) {
            return Ok(Vec::new());
        }
        let slot = self.annotation_slot(mailbox_id)?;
        let mut guard = lock_slot(&slot);
        self.ensure_resolved(mailbox_id, &mut guard, index)?;
        Ok(guard.store.resolve_query(root))
    }

    /// Renseigne `tag_ids` / `folder_ids` des résumés (échec journalisé, résumés laissés
    /// sans annotations : l'affichage du message ne doit pas en dépendre).
    fn decorate<'a>(
        &self,
        mailbox_id: &str,
        index: &Arc<MailboxIndex>,
        summaries: impl Iterator<Item = &'a mut MessageSummary>,
    ) {
        let result = self.annotation_slot(mailbox_id).and_then(|slot| {
            let mut guard = lock_slot(&slot);
            self.ensure_resolved(mailbox_id, &mut guard, index)?;
            for summary in summaries {
                guard.store.decorate(summary);
            }
            Ok(())
        });
        if let Err(e) = result {
            log::warn!("annotations de {mailbox_id} indisponibles : {e}");
        }
    }

    /// Résout les clés annotées pour `index` si ce n'est pas déjà fait (index ouvert ou
    /// remplacé depuis la dernière résolution : ouverture, réindexation), après migration des
    /// clés de position héritées.
    fn ensure_resolved(
        &self,
        mailbox_id: &str,
        slot: &mut AnnotationSlot,
        index: &Arc<MailboxIndex>,
    ) -> Result<()> {
        let current = slot
            .resolved_for
            .as_ref()
            .is_some_and(|weak| std::ptr::eq(weak.as_ptr(), Arc::as_ptr(index)));
        if current && slot.store.is_resolved() {
            return Ok(());
        }
        if !slot.store.legacy_position_keys().is_empty() {
            let indexed_mtime = read_meta(&self.index_dir(mailbox_id)).map(|meta| meta.modified_at);
            migrate_legacy_position_keys(slot, index, indexed_mtime);
        }
        let keys = slot.store.annotated_keys();
        let pairs = index.ids_for_keys(&keys)?;
        slot.store.set_resolution(pairs);
        slot.resolved_for = Some(Arc::downgrade(index));
        Ok(())
    }

    // -------------------------------------------------------------- interne

    /// Annule un job d'indexation (en cours ou en attente dans la file).
    fn signal_cancel(&self, cancel: &AtomicBool) {
        cancel.store(true, Ordering::SeqCst);
        self.indexing_queue.wake();
    }

    fn lock_map(&self) -> MutexGuard<'_, HashMap<String, MailboxEntry>> {
        self.mailboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_annotations(&self) -> MutexGuard<'_, AnnotationSlots> {
        self.annotations.lock().unwrap_or_else(PoisonError::into_inner)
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
        if meta.index_format != INDEX_FORMAT_VERSION {
            return Err(MSG_OLD_FORMAT);
        }
        if meta.id != id {
            return Err(MSG_UNREADABLE_INDEX);
        }
        let index = MailboxIndex::open(&index_dir).map_err(|e| {
            log::warn!("{} : {e}", index_dir.display());
            MSG_UNREADABLE_INDEX
        })?;
        let info = ready_info(id, path, &meta, &index).ok_or(MSG_UNREADABLE_INDEX)?;
        Ok((info, Arc::new(index)))
    }

    /// Enregistre l'entrée en statut `indexing` et lance le job dans un thread dédié.
    /// `keep_previous` : l'entrée courante (statut `ready`, index ouvert) reste consultable
    /// pendant la reconstruction ; elle garde son statut, avec `progress` renseigné.
    #[allow(clippy::too_many_arguments)]
    fn start_job(
        &self,
        map: &mut HashMap<String, MailboxEntry>,
        id: &str,
        path: &Path,
        size: u64,
        mtime: i64,
        emitter: Arc<dyn Emitter>,
        keep_previous: bool,
    ) -> Result<MailboxInfo> {
        let previous = map.get_mut(id).and_then(|entry| {
            // Un job encore en cours pour cette mailbox est remplacé.
            if let Some(cancel) = entry.cancel.take() {
                self.signal_cancel(&cancel);
            }
            if keep_previous {
                entry.index.clone().map(|index| (entry.info.clone(), index))
            } else {
                None
            }
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let mut info = match &previous {
            Some((info, _)) => info.clone(),
            None => {
                let mut info = base_info(id, path, size, mtime);
                info.status = MailboxStatus::Indexing;
                info
            }
        };
        let phase = if self.indexing_queue.is_full() {
            IndexingPhase::Queued
        } else {
            IndexingPhase::Scanning
        };
        info.progress = Some(initial_progress(id, phase, size));

        let state = self.clone();
        let job_id = id.to_string();
        let job_path = path.to_path_buf();
        let job_cancel = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name(format!("indexer-{id}"))
            .spawn(move || {
                let job = Job {
                    id: &job_id,
                    path: &job_path,
                    size,
                    cancel: &job_cancel,
                    emitter: emitter.as_ref(),
                    keep_previous,
                };
                state.run_job(&job);
            })
            .map_err(|e| AppError::Other(format!("démarrage de l'indexation impossible : {e}")))?;

        // Le job attend le verrou de la map (tenu par l'appelant) avant de publier quoi que ce
        // soit : l'entrée est donc toujours en place quand il démarre.
        map.insert(
            id.to_string(),
            MailboxEntry {
                info: info.clone(),
                index: previous.map(|(_, index)| index),
                cancel: Some(cancel),
            },
        );
        Ok(info)
    }

    /// Corps du thread d'indexation. L'index est construit dans un dossier à part
    /// (`<id>.staging`) puis substitué à l'index courant une fois complet : annuler, échouer
    /// ou quitter pendant une réindexation laisse l'index précédent intact.
    fn run_job(&self, job: &Job<'_>) {
        let Job {
            id,
            path,
            size,
            cancel,
            emitter,
            keep_previous,
        } = *job;
        let lock = self.job_lock(id);
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let index_dir = self.index_dir(id);
        let staging_dir = self.staging_dir(id);

        // Place dans la file globale (attente en phase `queued`, annulable), rendue dès la fin
        // de l'indexation proprement dite.
        let permit = self.indexing_queue.acquire(cancel, || {
            self.on_job_progress(id, cancel, initial_progress(id, IndexingPhase::Queued, size), emitter);
        });
        let result = if permit.is_none() || cancel.load(Ordering::SeqCst) {
            Err(AppError::Cancelled)
        } else {
            if !keep_previous {
                // Index obsolète ou incomplet : inutile de le garder pendant l'indexation.
                if let Err(e) = remove_dir_if_exists(&index_dir) {
                    log::warn!("suppression de {} impossible : {e}", index_dir.display());
                }
            }
            // Une panique (bogue) ne doit pas laisser la mailbox bloquée en `indexing`.
            std::panic::catch_unwind(AssertUnwindSafe(|| {
                index_mailbox(id, path, &staging_dir, cancel, &mut |progress| {
                    self.on_job_progress(id, cancel, progress, emitter);
                })
            }))
            .unwrap_or_else(|panic| {
                log::error!(
                    "panique pendant l'indexation de {id} : {}",
                    panic_message(panic.as_ref())
                );
                if let Err(e) = remove_dir_if_exists(&staging_dir) {
                    log::warn!("suppression de {} impossible : {e}", staging_dir.display());
                }
                Err(AppError::Other(MSG_INTERNAL.to_string()))
            })
        };
        drop(permit);

        // Substitution de l'index : l'entrée est d'abord détachée de l'ancien index (fermé dès
        // que les recherches en cours se terminent ; indispensable sous Windows avant de
        // déplacer ses fichiers). Les lectures de l'index attendent la fin de la substitution
        // (`promotion`, libérée après la mise à jour de l'entrée).
        let mut promotion: Option<PromotionGuard> = None;
        let promoted = match result {
            Ok(_) => {
                {
                    let mut promotions = self.promotions.lock();
                    let mut map = self.lock_map();
                    let Some(entry) = map.get_mut(id).filter(|e| is_current(e, cancel)) else {
                        drop(map);
                        drop(promotions);
                        discard_staging(&staging_dir);
                        return; // mailbox retirée ou job remplacé entre-temps
                    };
                    if entry.index.take().is_some() {
                        entry.info.status = MailboxStatus::Indexing;
                        promotions.pending.insert(id.to_string());
                        promotion = Some(PromotionGuard {
                            promotions: Arc::clone(&self.promotions),
                            mailbox_id: id.to_string(),
                        });
                    }
                }
                // Ouverture de l'index hors du verrou de la map.
                promote_staged_index(&index_dir, &staging_dir).map(|()| {
                    let meta = read_meta(&index_dir);
                    let index = MailboxIndex::open(&index_dir);
                    let info = match (&meta, &index) {
                        (Some(meta), Ok(index)) => ready_info(id, path, meta, index),
                        _ => None,
                    };
                    (meta, index, info)
                })
            }
            Err(e) => Err(e),
        };

        let mut map = self.lock_map();
        let Some(entry) = map.get_mut(id).filter(|e| is_current(e, cancel)) else {
            drop(map);
            drop(promotion);
            discard_staging(&staging_dir);
            return; // mailbox retirée ou job remplacé entre-temps
        };
        entry.cancel = None;
        entry.info.progress = None;
        match promoted {
            Ok((_, Ok(index), Some(info))) => {
                entry.info = info;
                entry.index = Some(Arc::new(index));
            }
            Ok((None, _, _)) => set_error(entry, MSG_INCOMPLETE.to_string()),
            Ok((_, Err(e), _)) => set_error(entry, e.to_string()),
            Ok((Some(_), Ok(_), None)) => set_error(entry, MSG_UNREADABLE_INDEX.to_string()),
            // Réindexation annulée ou en échec : l'index précédent, intact, reste en service.
            Err(e) if entry.index.is_some() => {
                if !matches!(e, AppError::Cancelled) {
                    log::warn!("réindexation de {id} en échec, index précédent conservé : {e}");
                }
            }
            Err(AppError::Cancelled) => set_error(entry, MSG_CANCELLED.to_string()),
            Err(e) => set_error(entry, e.to_string()),
        }
        let info = entry.info.clone();
        self.persist(&map);
        drop(map);
        drop(promotion);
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
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(metas) => {
                    self.registry_loaded.store(true, Ordering::SeqCst);
                    metas
                }
                Err(e) => {
                    log::warn!("{} illisible, ignoré : {e}", path.display());
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                log::warn!("{} illisible, ignoré : {e}", path.display());
                Vec::new()
            }
        };
        let mut map = self.lock_map();
        for meta in metas {
            // L'identifiant sert de nom de dossier (index_dir) : un registre altéré ne doit
            // jamais désigner un dossier hors de `indexes/` (`../..`, chemin absolu…).
            if !is_valid_mailbox_id(&meta.id) {
                log::warn!(
                    "entrée de {} ignorée : identifiant invalide {:?}",
                    path.display(),
                    meta.id
                );
                continue;
            }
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
                index_format: INDEX_FORMAT_VERSION,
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

fn lock_slot(slot: &Mutex<AnnotationSlot>) -> MutexGuard<'_, AnnotationSlot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Migre les clés de position `seq:<id>` de la v0.2.0 (ANN-R1) vers la clé de contenu `h:` du
/// message qui occupe cette position dans `index`, mais seulement si le fichier mbox indexé
/// n'a pas été modifié depuis la dernière écriture des annotations (les positions désignent
/// alors les mêmes messages). Sinon, ou si la position est vide ou occupée par un message à
/// Message-ID, la clé devient `orphan:seq:<id>` : conservée dans le fichier, jamais résolue
/// (aucune annotation n'est attribuée à un autre message). Échec journalisé, réessayé au
/// prochain accès.
fn migrate_legacy_position_keys(
    slot: &mut AnnotationSlot,
    index: &MailboxIndex,
    indexed_mtime: Option<i64>,
) {
    use crate::annotations::{CONTENT_KEY_PREFIX, ORPHAN_KEY_PREFIX};
    let legacy = slot.store.legacy_position_keys();
    if legacy.is_empty() {
        return;
    }
    let unchanged = matches!(
        (indexed_mtime, slot.store.file_mtime()),
        (Some(mbox), Some(annotations)) if mbox <= annotations
    );
    let targets: HashMap<u64, String> = if unchanged {
        let ids: Vec<u64> = legacy.iter().map(|(_, id)| *id).collect();
        match index.keys_for_ids(&ids) {
            Ok(pairs) => pairs.into_iter().collect(),
            Err(e) => {
                log::warn!("migration des clés d'annotation reportée : {e}");
                return;
            }
        }
    } else {
        HashMap::new()
    };
    let renames: Vec<(String, String)> = legacy
        .into_iter()
        .map(|(key, id)| match targets.get(&id) {
            Some(target) if target.starts_with(CONTENT_KEY_PREFIX) => (key, target.clone()),
            _ => {
                let orphan = format!("{ORPHAN_KEY_PREFIX}{key}");
                (key, orphan)
            }
        })
        .collect();
    let orphans = renames
        .iter()
        .filter(|(_, to)| to.starts_with(ORPHAN_KEY_PREFIX))
        .count();
    match slot.store.rename_keys(&renames) {
        Ok(()) if orphans > 0 => log::warn!(
            "{orphans} annotation(s) de messages sans Message-ID conservée(s) mais ignorée(s) : {}",
            if unchanged {
                "message introuvable à sa position"
            } else {
                "fichier mbox modifié depuis leur enregistrement"
            }
        ),
        Ok(()) => log::info!("{} clé(s) d'annotation migrée(s)", renames.len()),
        Err(e) => log::warn!("migration des clés d'annotation impossible : {e}"),
    }
}

/// Résout les clés nouvellement annotées (tous leurs messages : Message-ID dupliqué compris).
/// En cas d'échec, la résolution est invalidée (reconstruite au prochain accès).
fn resolve_new_keys(slot: &mut AnnotationSlot, index: &MailboxIndex, keys: &[String]) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    match index.ids_for_keys(keys) {
        Ok(pairs) => {
            slot.store.extend_resolution(pairs);
            Ok(())
        }
        Err(e) => {
            slot.store.clear_resolution();
            slot.resolved_for = None;
            Err(e)
        }
    }
}

/// Clés distinctes de `(id, clé)`, dans l'ordre d'apparition.
fn unique_keys(pairs: Vec<(u64, String)>) -> Vec<String> {
    let mut seen = HashSet::new();
    pairs
        .into_iter()
        .filter_map(|(_, key)| seen.insert(key.clone()).then_some(key))
        .collect()
}

/// La requête contient-elle un `tag:` ou un `folder:` ?
fn contains_annotation_node(node: &crate::query::Node) -> bool {
    use crate::query::Node;
    match node {
        Node::Tag(_) | Node::Folder(_) => true,
        Node::And(children) | Node::Or(children) => children.iter().any(contains_annotation_node),
        Node::Not(inner) => contains_annotation_node(inner),
        _ => false,
    }
}

/// `1234567` → `1 234 567`.
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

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
    write_atomic_with(path, bytes, |_| Ok(()))
}

/// [`write_atomic`] avec `before_rename(fichier temporaire)` appelé juste avant le `rename` :
/// un attribut posé à ce moment (quarantaine…) est présent dès que `path` existe.
/// Le nom temporaire est unique (processus + compteur) : des écritures concurrentes vers la
/// même destination ne se marchent pas dessus.
pub fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    before_rename: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::Other(format!("chemin invalide : {}", path.display())))?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(tmp_name);
    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        before_rename(&tmp)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Marque `path` comme téléchargé d'Internet, comme le font les clients mail : attribut
/// `com.apple.quarantine` sous macOS (Gatekeeper, propagé par l'Utilitaire d'archive),
/// flux `Zone.Identifier` (Mark-of-the-Web, zone Internet) sous Windows (SmartScreen, mode
/// protégé et blocage des macros Office). Sans effet sur les autres systèmes.
pub fn mark_as_downloaded(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let value = format!("0081;{now:x};{QUARANTINE_AGENT};");
        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| AppError::Other(format!("chemin invalide : {}", path.display())))?;
        let c_name = c"com.apple.quarantine";
        // SAFETY: chaînes C valides terminées par NUL ; `value` vit pendant l'appel et sa
        // longueur est passée explicitement.
        let rc = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c_name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                0,
            )
        };
        if rc != 0 {
            return Err(AppError::Io(std::io::Error::last_os_error()));
        }
    }
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(PathBuf::from(stream), b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = path;
    Ok(())
}

/// [`mark_as_downloaded`] sans échec : un système de fichiers qui ne prend pas en charge
/// l'attribut (FAT, partage réseau…) ne doit pas empêcher d'enregistrer ou d'ouvrir.
fn mark_downloaded_best_effort(path: &Path) -> Result<()> {
    if let Err(e) = mark_as_downloaded(path) {
        log::warn!("marquage « téléchargé » de {} impossible : {e}", path.display());
    }
    Ok(())
}

/// `Some(true)` si `path` existe avec exactement `bytes`, `Some(false)` s'il existe avec un
/// autre contenu, `None` s'il n'existe pas.
fn same_content(path: &Path, bytes: &[u8]) -> std::io::Result<Option<bool>> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() != bytes.len() as u64 => Ok(Some(false)),
        Ok(_) => Ok(Some(std::fs::read(path)? == bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Paramètres d'un job d'indexation (thread dédié).
#[derive(Clone, Copy)]
struct Job<'a> {
    id: &'a str,
    path: &'a Path,
    /// Taille du fichier (progression en attente).
    size: u64,
    cancel: &'a Arc<AtomicBool>,
    emitter: &'a dyn Emitter,
    /// L'index courant reste en service jusqu'au remplacement.
    keep_previous: bool,
}

/// Progression d'un job qui n'a encore rien lu.
fn initial_progress(id: &str, phase: IndexingPhase, total_bytes: u64) -> IndexingProgress {
    IndexingProgress {
        mailbox_id: id.to_string(),
        phase,
        bytes_read: 0,
        total_bytes,
        messages: 0,
        errors: 0,
        elapsed_ms: 0,
        message: None,
    }
}

/// Le job identifié par `cancel` est-il toujours celui de l'entrée ?
fn is_current(entry: &MailboxEntry, cancel: &Arc<AtomicBool>) -> bool {
    entry.cancel.as_ref().is_some_and(|c| Arc::ptr_eq(c, cancel))
}

fn discard_staging(staging_dir: &Path) {
    if let Err(e) = remove_dir_if_exists(staging_dir) {
        log::warn!("suppression de {} impossible : {e}", staging_dir.display());
    }
}

/// Remplace `index_dir` par `staging_dir` (index complet). En cas d'échec, l'ancien index est
/// remis en place si possible. L'ancien dossier non supprimable (Windows : fichiers encore
/// ouverts) est laissé comme orphelin, supprimé au prochain démarrage.
fn promote_staged_index(index_dir: &Path, staging_dir: &Path) -> Result<()> {
    let mut old_name = index_dir.as_os_str().to_owned();
    old_name.push(OLD_SUFFIX);
    let old_dir = PathBuf::from(old_name);
    remove_dir_if_exists(&old_dir)?;
    let had_previous = index_dir.exists();
    if had_previous {
        std::fs::rename(index_dir, &old_dir)?;
    }
    if let Err(e) = std::fs::rename(staging_dir, index_dir) {
        if had_previous && let Err(restore) = std::fs::rename(&old_dir, index_dir) {
            log::error!(
                "restauration de {} impossible : {restore}",
                index_dir.display()
            );
        }
        return Err(e.into());
    }
    if had_previous && let Err(e) = remove_dir_if_exists(&old_dir) {
        log::warn!(
            "suppression de l'ancien index {} impossible ({e}) : reportée au prochain démarrage",
            old_dir.display()
        );
    }
    Ok(())
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "cause inconnue".to_string())
}

/// Identifiant de mailbox bien formé : 16 chiffres hexadécimaux minuscules.
pub fn is_valid_mailbox_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Prend le verrou exclusif du dossier de données (`INSTANCE_LOCK_FILE`). Le verrou est
/// libéré quand le `File` retourné est fermé (fin du processus comprise, même brutale).
/// Erreur si une autre instance le détient déjà.
pub fn acquire_instance_lock(data_dir: &Path) -> Result<std::fs::File> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(INSTANCE_LOCK_FILE);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(AppError::Other(format!(
            "{} est déjà utilisé par une autre instance de Mbox Viewer",
            data_dir.display()
        ))),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Déplace les données d'un ancien emplacement (`legacy`, dans l'ordre de préférence) vers
/// `data_dir` si celui-ci ne contient pas encore de registre. Sans effet si aucun ancien
/// dossier n'a de `mailboxes.json`. Les échecs sont journalisés : au pire, les mailboxes
/// seront à rouvrir.
pub fn migrate_data_dir(legacy: &[PathBuf], data_dir: &Path) {
    if data_dir.join(REGISTRY_FILE).exists() {
        return;
    }
    let Some(source) = legacy
        .iter()
        .find(|dir| dir.as_path() != data_dir && dir.join(REGISTRY_FILE).is_file())
    else {
        return;
    };
    log::info!(
        "migration des données de {} vers {}",
        source.display(),
        data_dir.display()
    );
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        log::warn!("création de {} impossible : {e}", data_dir.display());
        return;
    }
    // Index et annotations d'abord : le registre n'est déplacé qu'une fois ceux-ci en place.
    for name in [INDEXES_DIR, ANNOTATIONS_DIR, REGISTRY_FILE] {
        let from = source.join(name);
        let to = data_dir.join(name);
        if !from.exists() {
            continue;
        }
        if let Err(e) = remove_dir_if_exists(&to).and_then(|()| Ok(std::fs::rename(&from, &to)?)) {
            log::warn!(
                "migration de {} impossible ({e}) : les mailboxes seront à rouvrir",
                from.display()
            );
            return;
        }
    }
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
    canonical_path_with(path, |p| std::fs::canonicalize(p))
}

/// [`canonical_path`] avec la fonction de canonisation injectée (tests). Si elle échoue
/// alors que le fichier est accessible (disque RAM, lecteur virtuel ou partage sous Windows,
/// où `GetFinalPathNameByHandleW` n'est pas pris en charge), repli sur le chemin absolu.
fn canonical_path_with(
    path: &Path,
    canonicalize: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> std::io::Result<PathBuf> {
    let canonical = match canonicalize(path) {
        Ok(canonical) => canonical,
        Err(e) => {
            if std::fs::metadata(path).is_err() {
                return Err(e);
            }
            log::debug!("{} : canonisation impossible ({e}), chemin absolu", path.display());
            std::path::absolute(path)?
        }
    };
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

/// Images inline en data URL base64 : parties `image/*` avec `Content-ID` effectivement
/// référencées par `cid:` dans le HTML, ≤ 2 Mo chacune, au plus
/// [`INLINE_IMAGES_MAX_COUNT`] images et [`INLINE_IMAGES_TOTAL_MAX_BYTES`] au total (au-delà,
/// l'image reste cassée). Le message n'est analysé qu'une fois, quel que soit le nombre
/// d'images (coût linéaire).
fn inline_images(raw: &[u8], html: Option<&str>, attachments: &[Attachment]) -> Vec<InlineImage> {
    let referenced = cid_references(html.unwrap_or_default());
    if referenced.is_empty() {
        return Vec::new();
    }
    // Candidats (position, Content-ID, type MIME), dans le budget annoncé (taille décodée).
    let mut seen: HashSet<String> = HashSet::new();
    let mut wanted: Vec<(usize, &str, String)> = Vec::new();
    let mut announced = 0usize;
    // Images référencées mais omises (nombre, taille unitaire ou budget total dépassés).
    let mut omitted = 0usize;
    for (position, attachment) in attachments.iter().enumerate() {
        let Some(content_id) = attachment.content_id.as_deref().filter(|c| !c.is_empty()) else {
            continue;
        };
        let key = normalize_cid(content_id);
        if !referenced.contains(&key) || seen.contains(&key) {
            continue;
        }
        let mime = attachment.mime_type.trim().to_ascii_lowercase();
        let mime_ok = mime.starts_with("image/")
            && mime
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'+' | b'-'));
        if !mime_ok {
            continue;
        }
        let size = usize::try_from(attachment.size).unwrap_or(usize::MAX);
        if wanted.len() >= INLINE_IMAGES_MAX_COUNT
            || size > INLINE_IMAGE_MAX_BYTES
            || announced.saturating_add(size) > INLINE_IMAGES_TOTAL_MAX_BYTES
        {
            omitted += 1;
            continue;
        }
        announced += size;
        seen.insert(key);
        wanted.push((position, content_id, mime));
    }
    if omitted > 0 {
        log::info!(
            "{omitted} image(s) inline omise(s) : au plus {INLINE_IMAGES_MAX_COUNT} images, \
             {INLINE_IMAGE_MAX_BYTES} octets chacune et {INLINE_IMAGES_TOTAL_MAX_BYTES} au total"
        );
    }
    if wanted.is_empty() {
        return Vec::new();
    }

    // Une seule analyse du message pour toutes les images.
    let positions: Vec<usize> = wanted.iter().map(|(position, _, _)| *position).collect();
    let decoded = attachments_bytes(raw, &positions);
    let mut out = Vec::with_capacity(wanted.len());
    let mut total = 0usize;
    for ((_, content_id, mime), result) in wanted.into_iter().zip(decoded) {
        match result {
            Ok((_, bytes))
                if bytes.len() <= INLINE_IMAGE_MAX_BYTES
                    && total.saturating_add(bytes.len()) <= INLINE_IMAGES_TOTAL_MAX_BYTES =>
            {
                total += bytes.len();
                let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
                out.push(InlineImage {
                    content_id: content_id.to_string(),
                    data_url: format!("data:{mime};base64,{data}"),
                    mime_type: mime,
                });
            }
            Ok(_) => log::info!("image inline {content_id} omise : budget dépassé"),
            Err(e) => log::debug!("image inline {content_id} ignorée : {e}"),
        }
    }
    out
}

/// Plus grande frontière de caractère ≤ `max`.
fn char_floor(s: &str, max: usize) -> usize {
    let mut end = max.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Corps texte coupé à `max` octets (frontière de caractère) suivi de [`TRUNCATION_MARKER`].
fn truncate_text_body(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    text.truncate(char_floor(&text, max));
    text.push_str("\n\n");
    text.push_str(TRUNCATION_MARKER);
    text
}

/// Corps HTML coupé à `max` octets, sans balise entamée (coupé avant un `<` non refermé),
/// suivi d'un paragraphe [`TRUNCATION_MARKER`].
fn truncate_html_body(mut html: String, max: usize) -> String {
    if html.len() <= max {
        return html;
    }
    let mut end = char_floor(&html, max);
    let kept = html.get(..end).unwrap_or_default();
    if let Some(open) = kept.rfind('<')
        && kept.rfind('>').is_none_or(|close| close < open)
    {
        end = open;
    }
    html.truncate(end);
    html.push_str("\n<p>");
    html.push_str(TRUNCATION_MARKER);
    html.push_str("</p>");
    html
}

/// Identifiants `cid:` référencés dans le HTML (normalisés comme [`normalize_cid`]), en un
/// seul balayage.
fn cid_references(html: &str) -> HashSet<String> {
    let bytes = html.as_bytes();
    let mut out = HashSet::new();
    let mut pos = 0;
    while let Some(found) = memchr::memchr2(b'c', b'C', bytes.get(pos..).unwrap_or_default()) {
        let start = pos + found;
        pos = start + 1;
        let is_cid = bytes
            .get(start..start + 4)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"cid:"));
        if !is_cid {
            continue;
        }
        let value_start = start + 4;
        let rest = bytes.get(value_start..).unwrap_or_default();
        // `cid:<id>` : jusqu'au `>` fermant ; sinon jusqu'à un délimiteur d'attribut ou d'URL.
        let len = match rest.first() {
            Some(b'<') => memchr::memchr(b'>', rest).map_or(rest.len(), |end| end + 1),
            _ => rest
                .iter()
                .position(|b| b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'>' | b'<' | b')'))
                .unwrap_or(rest.len()),
        };
        if let Some(value) = html.get(value_start..value_start + len) {
            let key = normalize_cid(value);
            if !key.is_empty() {
                out.insert(key);
            }
        }
        pos = value_start + len;
    }
    out
}

/// Même normalisation que le frontend (`src/lib/sanitize.ts`) : décodage `%XX`, sans `<>`
/// ni espaces de bord, en minuscules.
fn normalize_cid(value: &str) -> String {
    let decoded = percent_decode(value.trim());
    decoded
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_lowercase()
}

/// Décodage `%XX` ; valeur inchangée si une séquence est invalide (comme
/// `decodeURIComponent` qui échoue).
pub(crate) fn percent_decode(value: &str) -> Cow<'_, str> {
    if !value.contains('%') {
        return Cow::Borrowed(value);
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match hex {
                Some(b) => {
                    out.push(b);
                    i += 3;
                    continue;
                }
                None => return Cow::Borrowed(value),
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).map_or(Cow::Borrowed(value), Cow::Owned)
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
            if c.is_control()
                || is_invisible_format_char(c)
                || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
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

/// Caractères de mise en forme invisibles (catégorie Unicode Cf) : contrôles bidirectionnels
/// (`photo\u{202E}gpj.iso` s'affiche « photoosi.jpg »), espaces et jointures de largeur nulle,
/// trait d'union conditionnel, BOM.
pub(crate) fn is_invisible_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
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

/// Extensions refusées par `open_attachment` : exécutables, scripts, raccourcis, installeurs,
/// compléments Office, images disque montables (contournement classique de la quarantaine).
const DANGEROUS_EXTENSIONS: &[&str] = &[
    "app", "appimage", "application", "appinstaller", "appref-ms", "applescript", "appx",
    "appxbundle", "bash", "bat", "chm", "cmd", "com", "command", "cpl", "csh", "desktop",
    "diagcab", "dll", "dmg", "exe", "fileloc", "gadget", "hta", "img", "inf", "inetloc", "ins",
    "iso", "isp", "jar", "jnlp", "js", "jse", "ksh", "library-ms", "lnk", "mpkg", "msc", "msi",
    "msix", "msixbundle", "msp", "pif", "pkg", "pl", "ppam", "ps1", "ps1xml", "psc1", "psd1",
    "psm1", "py", "rb", "rdp", "reg", "run", "scf", "sct", "scpt", "scptd", "scr",
    "search-ms", "searchconnector-ms", "settingcontent-ms", "sh", "shb", "sparsebundle",
    "sparseimage", "sys", "terminal", "tool", "url", "vb", "vbe", "vbs", "vhd", "vhdx",
    "webloc", "website", "workflow", "ws", "wsb", "wsc", "wsf", "wsh", "xbap", "xlam", "xll",
    "xpi", "zsh",
];

/// Extensions ouvertes seulement après confirmation : archives (contenu arbitraire),
/// documents à macros, HTML/SVG (ouverts dans le navigateur avec JavaScript actif, sans les
/// protections du volet de lecture), certificats, OneNote, cabinets.
const CONFIRM_EXTENSIONS: &[&str] = &[
    "7z", "cab", "cer", "crt", "der", "docm", "dotm", "htm", "html", "mht", "mhtml", "one",
    "p7b", "potm", "ppsm", "pptm", "rar", "shtml", "sldm", "svg", "svgz", "xht", "xhtml",
    "xlsb", "xlsm", "xltm", "zip",
];

/// Risque d'une ouverture directe (application par défaut du système).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentRisk {
    /// Ouverture directe.
    Safe,
    /// Ouverture après confirmation explicite de l'utilisateur.
    Confirm,
    /// Ouverture directe refusée (enregistrer d'abord).
    Blocked,
}

/// Risque d'ouvrir directement un fichier nommé `name` (extension finale, casse et points ou
/// espaces finaux ignorés).
pub fn attachment_risk(name: &str) -> AttachmentRisk {
    let lower = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else {
        return AttachmentRisk::Safe;
    };
    if DANGEROUS_EXTENSIONS.contains(&ext) {
        AttachmentRisk::Blocked
    } else if CONFIRM_EXTENSIONS.contains(&ext) {
        AttachmentRisk::Confirm
    } else {
        AttachmentRisk::Safe
    }
}

/// `true` si l'ouverture directe du fichier pourrait exécuter du code.
pub fn is_dangerous_filename(name: &str) -> bool {
    attachment_risk(name) == AttachmentRisk::Blocked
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
    fn index_format_change_forces_reindex_but_app_version_is_informative() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let meta_path = env.state.index_dir(&ready.id).join(META_FILE);
        let mut meta: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&meta_path).expect("read")).expect("json");
        assert_eq!(meta["index_format"], INDEX_FORMAT_VERSION);

        // Autre version de l'application, même format d'index : réutilisé.
        meta["app_version"] = "0.0.1".into();
        std::fs::write(&meta_path, meta.to_string()).expect("write");
        let restored = AppState::load(env.data.clone());
        assert_eq!(restored.list().pop().map(|m| m.status), Some(MailboxStatus::Ready));

        // Index v0.1 (pas de `index_format`) : obsolète, réindexé à la réouverture.
        meta.as_object_mut().expect("objet").remove("index_format");
        std::fs::write(&meta_path, meta.to_string()).expect("write");
        let restored = AppState::load(env.data.clone());
        let info = restored.list().pop().expect("mailbox");
        assert_eq!(info.status, MailboxStatus::Stale);
        assert_eq!(info.status_message.as_deref(), Some(MSG_OLD_FORMAT));
        let collector = Arc::new(Collector::default());
        let reopened = restored.open_mailbox(&path, collector.clone()).expect("open");
        assert_eq!(reopened.status, MailboxStatus::Indexing);
        let again = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(again.message_count, 30);
    }

    // ------------------------------------------------------------ annotations

    fn tag_id(view: &AnnotationsView, name: &str) -> String {
        view.tags
            .iter()
            .find(|t| t.name == name)
            .map(|t| t.id.clone())
            .expect("tag")
    }

    fn folder_id(view: &AnnotationsView, name: &str) -> String {
        view.folders
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.id.clone())
            .expect("folder")
    }

    fn result_ids(resp: &SearchResponse) -> Vec<u64> {
        let mut ids: Vec<u64> = resp.items.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn tags_are_searchable_and_decorate_results_and_messages() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.as_str();
        let view = env.state.create_tag(id, "Urgent", 0).expect("tag");
        let urgent = tag_id(&view, "Urgent");
        let view = env.state.create_tag(id, "Atlas", 3).expect("tag");
        let atlas = tag_id(&view, "Atlas");
        let view = env
            .state
            .set_message_tags(id, &[0, 2, 9999], &[atlas.clone(), urgent.clone()], &[])
            .expect("set");
        assert_eq!(view.tags.iter().map(|t| t.count).collect::<Vec<_>>(), vec![2, 2]);

        let resp = env.state.search(id, "tag:urgent", 0, 50, None).expect("search");
        assert_eq!(result_ids(&resp), vec![0, 2]);
        assert!(resp.highlight_terms.is_empty());
        // Ordre des tag_ids = ordre de création (Urgent avant Atlas), pas l'ordre d'application.
        assert!(resp.items.iter().all(|s| s.tag_ids == vec![urgent.clone(), atlas.clone()]));

        // Négation et combinaison avec d'autres opérateurs.
        let resp = env.state.search(id, "-tag:Urgent", 0, 50, None).expect("not");
        assert_eq!(resp.total, 28);
        assert!(resp.items.iter().all(|s| s.tag_ids.is_empty()));
        let resp = env
            .state
            .search(id, "tag:Atlas has:attachment", 0, 50, None)
            .expect("has");
        assert_eq!(result_ids(&resp), vec![2]);
        let resp = env
            .state
            .search(id, "tag:Atlas from:alice", 0, 50, None)
            .expect("from");
        assert!(!resp.items.is_empty() && resp.total < 2, "{:?}", result_ids(&resp));
        assert!(resp.items.iter().all(|s| {
            s.from
                .iter()
                .any(|a| a.address.as_deref().unwrap_or("").contains("alice"))
        }));

        // Tag inconnu : aucun résultat + avertissement.
        let resp = env.state.search(id, "tag:Nope", 0, 50, None).expect("unknown");
        assert_eq!(resp.total, 0);
        assert!(resp.warnings.contains(&"Tag inconnu : \"Nope\"".to_string()), "{:?}", resp.warnings);

        // get_message : résumé et fil décorés.
        let detail = env.state.get_message(id, 0).expect("message");
        assert_eq!(detail.summary.tag_ids, vec![urgent.clone(), atlas.clone()]);
        let in_thread: Vec<(u64, Vec<String>)> = detail
            .thread
            .iter()
            .map(|s| (s.id, s.tag_ids.clone()))
            .collect();
        assert!(in_thread.contains(&(0, vec![urgent.clone(), atlas.clone()])));
        assert!(in_thread.contains(&(1, Vec::new())));
        assert!(in_thread.contains(&(2, vec![urgent.clone(), atlas.clone()])));

        // Retrait d'un tag sur un message.
        let view = env.state.set_message_tags(id, &[2], &[], std::slice::from_ref(&urgent)).expect("rm");
        assert_eq!(view.tags.iter().find(|t| t.id == urgent).map(|t| t.count), Some(1));
        assert!(env.state.set_message_tags(id, &[2], &["t_nope".into()], &[]).is_err());
    }

    #[test]
    fn folders_from_search_respect_the_cap_and_are_searchable() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.as_str();
        let view = env
            .state
            .create_folder(id, "Newsletters", Some("from:newsletter@lemondetech.example"))
            .expect("folder");
        let folder = folder_id(&view, "Newsletters");
        // Plafond dépassé : erreur claire, rien n'est ajouté.
        let err = env
            .state
            .add_search_to_folder_capped(id, &folder, "from:newsletter@lemondetech.example", 4)
            .expect_err("plafond");
        assert_eq!(err.kind(), "other");
        assert_eq!(err.to_string(), "Trop de résultats (5) pour un dossier (max 4)");
        assert_eq!(env.state.get_annotations(id).expect("view").folders[0].count, 0);

        let view = env
            .state
            .add_search_to_folder(id, &folder, "from:newsletter@lemondetech.example")
            .expect("add");
        assert_eq!(view.folders[0].count, 5);
        assert_eq!(view.folders[0].query.as_deref(), Some("from:newsletter@lemondetech.example"));
        let resp = env.state.search(id, "folder:newsletters", 0, 50, None).expect("search");
        assert_eq!(result_ids(&resp), vec![12, 13, 14, 15, 16]);
        assert!(resp.items.iter().all(|s| s.folder_ids == vec![folder.clone()]));
        // Idempotent ; ajout manuel puis retrait.
        let view = env
            .state
            .add_search_to_folder(id, &folder, "from:newsletter@lemondetech.example")
            .expect("again");
        assert_eq!(view.folders[0].count, 5);
        env.state.add_to_folder(id, &folder, &[0, 0, 777]).expect("manual");
        let view = env.state.remove_from_folder(id, &folder, &[12, 13]).expect("remove");
        assert_eq!(view.folders[0].count, 4);
        let resp = env.state.search(id, "folder:Newsletters -folder:Autre", 0, 50, None).expect("not");
        assert_eq!(result_ids(&resp), vec![0, 14, 15, 16]);
        assert!(resp.warnings.contains(&"Dossier inconnu : \"Autre\"".to_string()));
        // Dossier depuis une requête qui contient un tag.
        let view = env.state.create_tag(id, "T", 1).expect("tag");
        let t = tag_id(&view, "T");
        env.state.set_message_tags(id, &[3, 4], &[t], &[]).expect("tags");
        let view = env.state.create_folder(id, "Depuis tag", None).expect("folder");
        let from_tag = folder_id(&view, "Depuis tag");
        let view = env.state.add_search_to_folder(id, &from_tag, "tag:T").expect("add");
        assert_eq!(view.folders.iter().find(|f| f.id == from_tag).map(|f| f.count), Some(2));
        assert!(env.state.add_search_to_folder(id, "f_nope", "").is_err());
    }

    #[test]
    fn annotation_commands_check_mailbox_and_readiness() {
        let env = env();
        assert!(matches!(
            env.state.get_annotations("0123456789abcdef"),
            Err(AppError::MailboxNotFound(_))
        ));
        assert!(matches!(
            env.state.create_tag("0123456789abcdef", "x", 0),
            Err(AppError::MailboxNotFound(_))
        ));
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let view = env.state.create_tag(&ready.id, "x", 0).expect("tag");
        let x = tag_id(&view, "x");
        env.state.set_message_tags(&ready.id, &[1], std::slice::from_ref(&x), &[]).expect("set");
        // Fichier supprimé : mailbox `missing`, gestion des tags possible, assignation impossible.
        std::fs::remove_file(&path).expect("rm");
        assert!(env.state.get_message(&ready.id, 1).is_err());
        let view = env.state.get_annotations(&ready.id).expect("view");
        assert_eq!(view.tags[0].count, 1, "sans index : une unité par clé");
        env.state.update_tag(&ready.id, &x, Some("y"), None).expect("rename");
        assert!(env.state.set_message_tags(&ready.id, &[1], &[x], &[]).is_err());
    }

    #[test]
    fn annotations_persist_and_follow_mailbox_removal() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let view = env.state.create_tag(&ready.id, "Gardé", 5).expect("tag");
        let kept = tag_id(&view, "Gardé");
        env.state.set_message_tags(&ready.id, &[7], std::slice::from_ref(&kept), &[]).expect("set");
        let file = env.state.annotations_path(&ready.id);
        assert!(file.is_file());

        // Nouvel état (redémarrage) : annotations relues et résolues.
        let restored = AppState::load(env.data.clone());
        let resp = restored.search(&ready.id, "tag:gardé", 0, 50, None).expect("search");
        assert_eq!(result_ids(&resp), vec![7]);
        assert_eq!(resp.items[0].tag_ids, vec![kept]);

        restored.remove(&ready.id).expect("remove");
        assert!(!file.exists());
        assert!(matches!(
            restored.get_annotations(&ready.id),
            Err(AppError::MailboxNotFound(_))
        ));
    }

    fn open_ready_in(state: &AppState, path: &Path) -> MailboxInfo {
        let collector = Arc::new(Collector::default());
        let info = state.open_mailbox(path, collector.clone()).expect("open");
        if info.status == MailboxStatus::Ready {
            return info;
        }
        let ready = collector.wait_mailbox(|m| m.id == info.id && m.status != MailboxStatus::Indexing);
        assert_eq!(ready.status, MailboxStatus::Ready, "{ready:?}");
        ready
    }

    fn removed_backups(env: &Env) -> Vec<String> {
        let dir = env.data.join(ANNOTATIONS_DIR).join(REMOVED_ANNOTATIONS_DIR);
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(std::result::Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn annotations_follow_a_moved_or_renamed_mailbox_file() {
        // ANN-R2 : l'archive est rangée ailleurs et renommée ; l'ancienne entrée devient
        // `missing`, puis l'utilisateur la retire.
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let client = tag_id(&env.state.create_tag(&ready.id, "Client", 3).expect("tag"), "Client");
        env.state
            .set_message_tags(&ready.id, &[0, 1], std::slice::from_ref(&client), &[])
            .expect("set");
        let moved = env.work.join("Archives").join("2026 renommée.mbox");
        std::fs::create_dir_all(moved.parent().expect("parent")).expect("mkdir");
        std::fs::rename(&path, &moved).expect("move");

        let restored = AppState::load(env.data.clone());
        assert_eq!(restored.list()[0].status, MailboxStatus::Missing);
        let info = open_ready_in(&restored, &moved);
        assert_ne!(info.id, ready.id);
        let view = restored.get_annotations(&info.id).expect("view");
        assert_eq!(view.tags.len(), 1);
        assert_eq!((view.tags[0].name.as_str(), view.tags[0].count), ("Client", 2));
        let resp = restored.search(&info.id, "tag:Client", 0, 50, None).expect("search");
        assert_eq!(result_ids(&resp), vec![0, 1]);
        // Retirer l'ancienne entrée ne touche pas aux annotations reprises.
        restored.remove(&ready.id).expect("remove old");
        assert_eq!(restored.get_annotations(&info.id).expect("view").tags[0].count, 2);
        assert!(restored.annotations_path(&info.id).is_file());
    }

    #[test]
    fn removed_mailbox_annotations_are_set_aside_and_restored_on_reopen() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let tag = tag_id(&env.state.create_tag(&ready.id, "Gardé", 1).expect("tag"), "Gardé");
        env.state.set_message_tags(&ready.id, &[2], std::slice::from_ref(&tag), &[]).expect("set");
        let file = env.state.annotations_path(&ready.id);

        // Retirer met le fichier de côté au lieu de le supprimer.
        env.state.remove(&ready.id).expect("remove");
        assert!(!file.exists());
        let backups = removed_backups(&env);
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert!(backups[0].starts_with(&format!("{}.", ready.id)), "{backups:?}");
        // Le nettoyage des orphelins au démarrage ne touche pas aux sauvegardes.
        let restarted = AppState::load(env.data.clone());
        restarted.cleanup_orphan_indexes();
        drop(restarted);
        assert_eq!(removed_backups(&env).len(), 1);

        // Rouvrir le même fichier (inchangé) : annotations reprises.
        let (again, _) = open_ready(&env, &path);
        assert_eq!(again.id, ready.id);
        assert_eq!(env.state.get_annotations(&again.id).expect("view").tags[0].count, 1);
        assert!(removed_backups(&env).is_empty(), "sauvegarde consommée");

        // Fichier modifié entre le retrait et la réouverture : rien n'est repris.
        env.state.remove(&again.id).expect("remove");
        let mut data = std::fs::read(&path).expect("read");
        data.extend_from_slice(b"From x@y Mon Jan  1 00:00:00 2024\nMessage-ID: <new@x>\nSubject: n\n\nx\n\n");
        std::fs::write(&path, data).expect("write");
        let (third, _) = open_ready(&env, &path);
        assert!(env.state.get_annotations(&third.id).expect("view").tags.is_empty());
        assert_eq!(removed_backups(&env).len(), 1);
    }

    #[test]
    fn reads_and_assignments_wait_for_the_index_swap_ending_a_reindex() {
        // R5 : pendant la substitution d'index d'une réindexation (fichier inchangé), une
        // assignation ou une recherche attend le nouvel index au lieu d'échouer.
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.clone();
        let tag = tag_id(&env.state.create_tag(&id, "T", 0).expect("tag"), "T");
        // Début de substitution, comme `run_job` : substitution signalée, index détaché.
        let (index, guard) = {
            let mut promotions = env.state.promotions.lock();
            let mut map = env.state.lock_map();
            let entry = map.get_mut(&id).expect("entry");
            promotions.pending.insert(id.clone());
            entry.info.status = MailboxStatus::Indexing;
            let guard = PromotionGuard {
                promotions: Arc::clone(&env.state.promotions),
                mailbox_id: id.clone(),
            };
            (entry.index.take().expect("index"), guard)
        };
        let tagger = {
            let (state, id, tag) = (env.state.clone(), id.clone(), tag.clone());
            std::thread::spawn(move || state.set_message_tags(&id, &[0], &[tag], &[]))
        };
        let searcher = {
            let (state, id) = (env.state.clone(), id.clone());
            std::thread::spawn(move || state.search(&id, "", 0, 10, None))
        };
        {
            let pending = env.state.promotions.lock();
            let (_pending, wait) = env
                .state
                .promotions
                .changed
                .wait_timeout_while(pending, std::time::Duration::from_secs(20), |p| p.waiters < 2)
                .expect("attente");
            assert!(!wait.timed_out(), "les deux lectures doivent attendre la substitution");
        }
        // Fin de substitution : index (re)mis en place, puis lectures réveillées.
        {
            let mut map = env.state.lock_map();
            let entry = map.get_mut(&id).expect("entry");
            entry.index = Some(index);
            entry.info.status = MailboxStatus::Ready;
        }
        drop(guard);
        let view = tagger.join().expect("join").expect("assignation sans erreur « non prête »");
        assert_eq!(view.tags[0].count, 1);
        assert!(!searcher.join().expect("join").expect("recherche").items.is_empty());
        assert_eq!(env.state.get_annotations(&id).expect("view").tags[0].count, 1);
    }

    #[test]
    fn orphan_annotation_files_are_cleaned_with_a_trusted_registry() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        env.state.create_tag(&ready.id, "x", 0).expect("tag");
        let dir = env.data.join(ANNOTATIONS_DIR);
        let orphan = dir.join("fedcba9876543210.json");
        let orphan_bak = dir.join("fedcba9876543210.json.bak-20260101T000000");
        let leftover = dir.join(".0123456789abcdef.json.123.4.tmp");
        let unrelated = dir.join("notes.txt");
        let own_bak = dir.join(format!("{}.json.bak-20260101T000000", ready.id));
        for f in [&orphan, &orphan_bak, &leftover, &unrelated, &own_bak] {
            std::fs::write(f, b"{}").expect("write");
        }
        let restored = AppState::load(env.data.clone());
        restored.cleanup_orphan_indexes();
        assert!(!orphan.exists() && !orphan_bak.exists() && !leftover.exists());
        assert!(unrelated.exists() && own_bak.exists());
        assert!(env.state.annotations_path(&ready.id).is_file());
    }

    #[test]
    fn annotations_are_remapped_after_reindexing_a_modified_file() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.as_str();
        let original = env.state.get_message(id, 4).expect("msg").summary;
        let view = env.state.create_tag(id, "Suivi", 2).expect("tag");
        let suivi = tag_id(&view, "Suivi");
        env.state.set_message_tags(id, &[4], std::slice::from_ref(&suivi), &[]).expect("set");
        assert_eq!(
            result_ids(&env.state.search(id, "tag:Suivi", 0, 50, None).expect("s")),
            vec![4]
        );

        // Un message ajouté en tête : tous les ids sont décalés de 1.
        let mut data = b"From x@y Mon Jan  1 00:00:00 2024\nMessage-ID: <prepended@x>\nSubject: premier\n\nbonjour\n\n".to_vec();
        data.extend(std::fs::read(&path).expect("read"));
        std::fs::write(&path, data).expect("write");
        let collector = Arc::new(Collector::default());
        env.state.reindex(id, collector.clone()).expect("reindex");
        let again = collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);
        assert_eq!(again.message_count, 31);

        let resp = env.state.search(id, "tag:Suivi", 0, 50, None).expect("after");
        assert_eq!(result_ids(&resp), vec![5]);
        assert_eq!(resp.items[0].subject, original.subject);
        assert_eq!(resp.items[0].tag_ids, vec![suivi]);
        assert_eq!(env.state.get_annotations(id).expect("view").tags[0].count, 1);
    }

    /// Message mbox sans Message-ID (brouillon, notification…).
    fn no_mid_message(subject: &str) -> String {
        format!(
            "From x@y Mon Jan  1 00:00:00 2024\nFrom: a@b.c\nSubject: {subject}\n\
             Date: Mon, 1 Jan 2024 00:00:00 +0000\n\ncorps {subject}\n\n"
        )
    }

    fn reindex_ready(env: &Env, id: &str) -> MailboxInfo {
        let collector = Arc::new(Collector::default());
        env.state.reindex(id, collector.clone()).expect("reindex");
        collector.wait_mailbox(|m| m.status != MailboxStatus::Indexing && m.progress.is_none())
    }

    fn subjects(resp: &SearchResponse) -> Vec<String> {
        let mut out: Vec<String> = resp.items.iter().map(|m| m.subject.clone()).collect();
        out.sort();
        out
    }

    #[test]
    fn annotations_without_message_id_follow_their_message_when_the_file_changes() {
        // ANN-R1 : ajout en tête puis compaction Thunderbird (message supprimé retiré).
        let env = env();
        let path = env.work.join("brouillons.mbox");
        let expunged = "From - Mon Jan  1 00:00:00 2024\nX-Mozilla-Status: 0009\n\
                        Message-ID: <gone@x>\nSubject: supprimé\n\nx\n\n";
        std::fs::write(
            &path,
            [expunged.to_string(), no_mid_message("Alpha"), no_mid_message("Bravo")].concat(),
        )
        .expect("write");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.as_str();
        let tag = tag_id(&env.state.create_tag(id, "Garder", 0).expect("tag"), "Garder");
        let folder = folder_id(&env.state.create_folder(id, "Suivi", None).expect("f"), "Suivi");
        // Alpha est en position 1 (le message supprimé occupe la position 0).
        env.state.set_message_tags(id, &[1], std::slice::from_ref(&tag), &[]).expect("tag");
        env.state.add_to_folder(id, &folder, &[2]).expect("folder");
        assert_eq!(subjects(&env.state.search(id, "tag:Garder", 0, 50, None).expect("s")), ["Alpha"]);

        // Compaction : le message supprimé disparaît, les positions changent.
        std::fs::write(&path, [no_mid_message("Alpha"), no_mid_message("Bravo")].concat())
            .expect("compact");
        assert_eq!(reindex_ready(&env, id).status, MailboxStatus::Ready);
        assert_eq!(subjects(&env.state.search(id, "tag:Garder", 0, 50, None).expect("s")), ["Alpha"]);
        assert_eq!(subjects(&env.state.search(id, "folder:Suivi", 0, 50, None).expect("s")), ["Bravo"]);

        // Ajout en tête d'un autre message sans Message-ID.
        let mut data = no_mid_message("Zulu").into_bytes();
        data.extend(std::fs::read(&path).expect("read"));
        std::fs::write(&path, data).expect("prepend");
        assert_eq!(reindex_ready(&env, id).status, MailboxStatus::Ready);
        let resp = env.state.search(id, "tag:Garder", 0, 50, None).expect("s");
        assert_eq!(subjects(&resp), ["Alpha"]);
        assert_eq!(resp.items[0].id, 1);
        assert_eq!(subjects(&env.state.search(id, "folder:Suivi", 0, 50, None).expect("s")), ["Bravo"]);
        let view = env.state.get_annotations(id).expect("view");
        assert_eq!((view.tags[0].count, view.folders[0].count), (1, 1));
    }

    #[test]
    fn legacy_position_keys_are_migrated_only_when_the_file_is_unchanged() {
        let env = env();
        let path = env.work.join("v020.mbox");
        let with_mid = "From x@y Mon Jan  1 00:00:00 2024\nMessage-ID: <c@x>\nSubject: Charlie\n\nc\n\n";
        std::fs::write(
            &path,
            [no_mid_message("Alpha"), no_mid_message("Bravo"), with_mid.to_string()].concat(),
        )
        .expect("write");
        let (ready, _) = open_ready(&env, &path);
        let id = ready.id.clone();
        // Fichier d'annotations écrit par la v0.2.0 : clés de position `seq:<id>`.
        let legacy = serde_json::json!({
            "version": 1,
            "tags": [{"id": "t_1", "name": "Garder", "color": 0}],
            "folders": [{"id": "f_1", "name": "Suivi"}],
            "messages": {
                "seq:1": {"tags": ["t_1"]},
                "seq:2": {"folders": ["f_1"]},
                "seq:9": {"folders": ["f_1"]}
            }
        });
        let json_path = env.state.annotations_path(&id);
        let write_legacy = || {
            std::fs::create_dir_all(json_path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&json_path, legacy.to_string()).expect("json");
        };
        let keys_on_disk = || -> Vec<String> {
            let v: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&json_path).expect("read")).expect("json");
            let mut keys: Vec<String> = v["messages"]
                .as_object()
                .expect("messages")
                .keys()
                .cloned()
                .collect();
            keys.sort();
            keys
        };

        // Fichier mbox inchangé depuis la dernière écriture des annotations : migration.
        write_legacy();
        let restored = AppState::load(env.data.clone());
        let resp = restored.search(&id, "tag:Garder", 0, 50, None).expect("search");
        assert_eq!(subjects(&resp), ["Bravo"]);
        let keys = keys_on_disk();
        assert!(keys.iter().any(|k| k.starts_with("h:")), "{keys:?}");
        // Position occupée par un message à Message-ID, ou absente : clé conservée, ignorée.
        assert!(keys.contains(&"orphan:seq:2".to_string()) && keys.contains(&"orphan:seq:9".to_string()));
        assert!(!keys.iter().any(|k| k.starts_with("seq:")), "{keys:?}");
        assert_eq!(restored.get_annotations(&id).expect("view").folders[0].count, 0);
        drop(restored);

        // Fichier mbox modifié après la dernière écriture : aucune attribution par position.
        write_legacy();
        let past = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        std::fs::File::options()
            .write(true)
            .open(&json_path)
            .and_then(|f| f.set_modified(past))
            .expect("mtime");
        let restored = AppState::load(env.data.clone());
        let resp = restored.search(&id, "tag:Garder", 0, 50, None).expect("search");
        assert!(resp.items.is_empty(), "{:?}", subjects(&resp));
        assert_eq!(
            keys_on_disk(),
            ["orphan:seq:1", "orphan:seq:2", "orphan:seq:9"].map(String::from)
        );
        // Plus tard (nouvelle écriture, fichier d'annotations plus récent) : toujours ignorées.
        restored.create_tag(&id, "Autre", 1).expect("tag");
        let again = AppState::load(env.data.clone());
        assert!(again.search(&id, "tag:Garder", 0, 50, None).expect("s").items.is_empty());
    }

    #[test]
    fn duplicate_message_ids_share_annotations() {
        let env = env();
        let path = copy_fixture(&env, "duplicate-message-id.mbox");
        let (ready, _) = open_ready(&env, &path);
        let view = env.state.create_tag(&ready.id, "Doublon", 0).expect("tag");
        let t = tag_id(&view, "Doublon");
        let view = env.state.set_message_tags(&ready.id, &[0], &[t], &[]).expect("set");
        assert_eq!(view.tags[0].count, 2);
        let resp = env.state.search(&ready.id, "tag:Doublon", 0, 50, None).expect("search");
        assert_eq!(result_ids(&resp), vec![0, 1]);
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(500_000), "500 000");
        assert_eq!(group_thousands(1_234_567), "1 234 567");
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
    fn remove_and_reindex_release_the_index_before_deleting_it() {
        let env = env();
        let path = copy_fixture(&env, "dates.mbox");
        let (ready, _) = open_ready(&env, &path);
        // Fichier modifié : la réindexation repart de zéro et supprime l'ancien index ; il ne
        // doit plus être ouvert par l'état (sinon suppression impossible sous Windows).
        let old = Arc::downgrade(&env.state.get_index(&ready.id).expect("index"));
        let mut data = std::fs::read(&path).expect("read");
        data.extend_from_slice(b"\nFrom a@b Mon Jan  8 09:15:00 2024\nSubject: new\n\nhello\n");
        std::fs::write(&path, data).expect("write");
        let collector = Arc::new(Collector::default());
        let info = env.state.reindex(&ready.id, collector.clone()).expect("reindex");
        assert_eq!(info.status, MailboxStatus::Indexing);
        assert!(old.upgrade().is_none(), "ancien index relâché dès la réindexation");
        collector.wait_mailbox(|m| m.status == MailboxStatus::Ready);

        let current = Arc::downgrade(&env.state.get_index(&ready.id).expect("index"));
        env.state.remove(&ready.id).expect("remove");
        assert!(current.upgrade().is_none(), "index relâché par remove");
        assert!(!env.state.index_dir(&ready.id).exists());
    }

    #[test]
    fn indexing_jobs_beyond_the_limit_wait_queued_and_can_be_cancelled() {
        let env = env();
        // Toutes les places occupées (indexations en cours ailleurs).
        let permits: Vec<QueuePermit> = (0..MAX_CONCURRENT_INDEXING)
            .map(|_| {
                env.state
                    .indexing_queue
                    .acquire(&AtomicBool::new(false), || {})
                    .expect("place libre")
            })
            .collect();
        let first = copy_fixture(&env, "dates.mbox");
        let second = copy_fixture(&env, "crlf.mbox");
        let collector = Arc::new(Collector::default());
        let a = env.state.open_mailbox(&first, collector.clone()).expect("open a");
        let b = env.state.open_mailbox(&second, collector.clone()).expect("open b");
        for info in [&a, &b] {
            assert_eq!(info.status, MailboxStatus::Indexing);
            assert_eq!(info.progress.as_ref().map(|p| p.phase), Some(IndexingPhase::Queued));
        }
        // Annulation pendant l'attente.
        env.state.cancel(&b.id).expect("cancel");
        let cancelled = collector.wait_mailbox(|m| m.id == b.id);
        assert_eq!(cancelled.status, MailboxStatus::Error);
        assert_eq!(cancelled.status_message.as_deref(), Some(MSG_CANCELLED));
        assert_eq!(collector.mailbox_events(), 1, "a attend toujours");
        assert_eq!(
            env.state.list().iter().find(|m| m.id == a.id).map(|m| m.status),
            Some(MailboxStatus::Indexing)
        );
        // Une place se libère : a démarre et se termine.
        drop(permits);
        let ready = collector.wait_mailbox(|m| m.id == a.id);
        assert_eq!((ready.status, ready.message_count), (MailboxStatus::Ready, 3));
        let phases: Vec<IndexingPhase> = collector
            .progress()
            .into_iter()
            .filter(|p| p.mailbox_id == a.id)
            .map(|p| p.phase)
            .collect();
        assert_eq!(phases.first(), Some(&IndexingPhase::Queued), "{phases:?}");
        assert_eq!(phases.last(), Some(&IndexingPhase::Done), "{phases:?}");
        assert!(!env.state.indexing_queue.is_full());
    }

    #[test]
    fn indexing_queue_admits_at_most_the_limit_and_wakes_waiters() {
        let queue = Arc::new(IndexingQueue::default());
        let never = AtomicBool::new(false);
        let held: Vec<QueuePermit> = (0..MAX_CONCURRENT_INDEXING)
            .map(|_| queue.acquire(&never, || {}).expect("place"))
            .collect();
        assert!(queue.is_full());
        let (tx, rx) = std::sync::mpsc::channel();
        let waiter = {
            let queue = Arc::clone(&queue);
            std::thread::spawn(move || {
                let cancel = AtomicBool::new(false);
                let permit = queue.acquire(&cancel, || tx.send("en attente").expect("send"));
                permit.is_some()
            })
        };
        // Le job attend (notification « en attente » reçue) tant qu'aucune place n'est libre.
        assert_eq!(rx.recv().expect("attente"), "en attente");
        drop(held);
        assert!(waiter.join().expect("join"), "place obtenue après libération");
        assert!(!queue.is_full());
        // Jeton déjà annulé : refus immédiat, même avec une place libre.
        assert!(queue.acquire(&AtomicBool::new(true), || {}).is_none());
    }

    #[test]
    fn indexing_queue_serves_waiters_in_arrival_order_and_skips_cancelled_ones() {
        // LC-3 : les mailboxes en attente démarrent dans l'ordre d'ouverture.
        const WAITERS: usize = 8;
        let queue = Arc::new(IndexingQueue::default());
        let never = AtomicBool::new(false);
        let mut held: Vec<QueuePermit> = (0..MAX_CONCURRENT_INDEXING)
            .map(|_| queue.acquire(&never, || {}).expect("place"))
            .collect();
        let cancels: Vec<Arc<AtomicBool>> =
            (0..WAITERS).map(|_| Arc::new(AtomicBool::new(false))).collect();
        let (started_tx, started_rx) = std::sync::mpsc::channel::<usize>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let mut waiters = Vec::new();
        for (n, cancel) in cancels.iter().enumerate() {
            let (waiting_tx, waiting_rx) = std::sync::mpsc::channel();
            let queue = Arc::clone(&queue);
            let cancel = Arc::clone(cancel);
            let started_tx = started_tx.clone();
            let release_rx = Arc::clone(&release_rx);
            waiters.push(std::thread::spawn(move || {
                let permit = queue.acquire(&cancel, || waiting_tx.send(()).expect("send"));
                if permit.is_some() {
                    started_tx.send(n).expect("started");
                    // Garde sa place jusqu'au signal suivant du test.
                    let _ = release_rx.lock().expect("rx").recv();
                }
            }));
            // Le suivant n'arrive qu'une fois celui-ci en attente.
            waiting_rx.recv().expect("en attente");
        }
        // Le n° 2 est annulé pendant son attente : il ne doit jamais bloquer la file.
        cancels[2].store(true, Ordering::SeqCst);
        queue.wake();
        // Une seule place se libère à chaque étape : exactement un job est admis.
        let mut order = Vec::new();
        held.pop();
        order.push(started_rx.recv().expect("admis"));
        held.pop();
        order.push(started_rx.recv().expect("admis"));
        while order.len() < WAITERS - 1 {
            release_tx.send(()).expect("release");
            order.push(started_rx.recv().expect("admis"));
        }
        for _ in 0..MAX_CONCURRENT_INDEXING {
            release_tx.send(()).expect("release");
        }
        for waiter in waiters {
            waiter.join().expect("join");
        }
        let expected: Vec<usize> = (0..WAITERS).filter(|n| *n != 2).collect();
        assert_eq!(order, expected);
        assert!(!queue.is_full());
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
        env.state
            .save_attachment(id, 2, 0, |_| Some(dest.clone()))
            .expect("save");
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

    /// Message MIME `multipart/mixed` : `parts` = (en-têtes de la partie, contenu base64).
    fn mime_message(subject: &str, html: Option<&str>, parts: &[(String, Vec<u8>)]) -> String {
        let mut out = format!(
            "From a@example.com Mon Jan  8 09:15:00 2024\n\
             From: A <a@example.com>\n\
             Subject: {subject}\n\
             Date: Mon, 8 Jan 2024 09:15:00 +0000\n\
             MIME-Version: 1.0\n\
             Content-Type: multipart/related; boundary=\"BOUNDARY\"\n\n"
        );
        match html {
            Some(html) => out.push_str(&format!(
                "--BOUNDARY\nContent-Type: text/html; charset=utf-8\n\n{html}\n"
            )),
            None => out.push_str("--BOUNDARY\nContent-Type: text/plain; charset=utf-8\n\nCorps.\n"),
        }
        for (headers, content) in parts {
            let data = base64::engine::general_purpose::STANDARD.encode(content);
            out.push_str(&format!(
                "--BOUNDARY\n{headers}\nContent-Transfer-Encoding: base64\n\n{data}\n"
            ));
        }
        out.push_str("--BOUNDARY--\n\n");
        out
    }

    fn attachment_part(filename: &str, mime: &str, content: &[u8]) -> (String, Vec<u8>) {
        (
            format!(
                "Content-Type: {mime}; name=\"{filename}\"\n\
                 Content-Disposition: attachment; filename=\"{filename}\""
            ),
            content.to_vec(),
        )
    }

    /// Mailbox prête d'un seul message contenant les pièces jointes `parts`.
    fn ready_single(env: &Env, name: &str, html: Option<&str>, parts: &[(String, Vec<u8>)]) -> String {
        let path = env.work.join(name);
        std::fs::write(&path, mime_message("pj", html, parts)).expect("write");
        open_ready(env, &path).0.id
    }

    #[cfg(target_os = "macos")]
    fn quarantine_of(path: &Path) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("path");
        let mut buf = vec![0u8; 256];
        // SAFETY: tampon valide de `buf.len()` octets, chaînes C terminées par NUL.
        let len = unsafe {
            libc::getxattr(
                c_path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
                0,
            )
        };
        let len = usize::try_from(len).ok()?;
        buf.truncate(len);
        String::from_utf8(buf).ok()
    }

    #[test]
    fn saved_and_opened_attachments_are_marked_as_downloaded() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let saved = env.work.join("saved.pdf");
        let written = env
            .state
            .save_attachment(&ready.id, 2, 0, |_| Some(saved.clone()))
            .expect("save");
        assert_eq!(written.as_deref(), Some(saved.as_path()));
        let temp = env.state.write_attachment_to_temp(&ready.id, 2, 0).expect("temp");
        for file in [&saved, &temp] {
            #[cfg(target_os = "macos")]
            {
                let q = quarantine_of(file).unwrap_or_default();
                assert!(q.starts_with("0081;"), "{}: {q:?}", file.display());
                assert!(q.contains(";Mbox Viewer;"), "{q:?}");
            }
            #[cfg(windows)]
            {
                let zone = std::fs::read_to_string(format!("{}:Zone.Identifier", file.display()))
                    .expect("Zone.Identifier");
                assert!(zone.contains("ZoneId=3"), "{zone:?}");
            }
            assert!(file.is_file());
        }
        // Le registre n'est pas marqué (write_atomic générique inchangé).
        #[cfg(target_os = "macos")]
        assert_eq!(quarantine_of(&env.data.join(REGISTRY_FILE)), None);
    }

    #[test]
    fn save_attachment_proposes_a_sanitized_name_and_handles_cancel() {
        let env = env();
        let id = ready_single(
            &env,
            "save.mbox",
            None,
            &[attachment_part("../..\\rapport\u{202E}fdp.exe", "application/pdf", b"%PDF-1.4")],
        );
        // Annulé : rien n'est écrit, pas d'erreur.
        let mut proposed = None;
        let cancelled = env
            .state
            .save_attachment(&id, 0, 0, |name| {
                proposed = Some(name.to_string());
                None
            })
            .expect("annulation");
        assert_eq!(cancelled, None);
        // Nom assaini (sans séparateur ni caractère bidi), proposé au dialogue.
        assert_eq!(proposed.as_deref(), Some("rapport_fdp.exe"));
        assert_eq!(std::fs::read_dir(&env.work).expect("ls").count(), 1, "seul le mbox");

        let dest = env.work.join("choisi.pdf");
        let written = env
            .state
            .save_attachment(&id, 0, 0, |_| Some(dest.clone()))
            .expect("save");
        assert_eq!(written, Some(dest.clone()));
        assert_eq!(std::fs::read(&dest).expect("read"), b"%PDF-1.4");
        // Pièce jointe inexistante : erreur avant tout dialogue.
        let mut asked = false;
        assert!(env
            .state
            .save_attachment(&id, 0, 9, |_| {
                asked = true;
                None
            })
            .is_err());
        assert!(!asked);
    }

    #[test]
    fn concurrent_opens_of_the_same_attachment_all_succeed() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let results: Vec<Result<PathBuf>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| env.state.write_attachment_to_temp(&ready.id, 2, 0)))
                .collect();
            handles.into_iter().map(|h| h.join().expect("join")).collect()
        });
        let expected = env.state.attachment(&ready.id, 2, 0).expect("attachment").1;
        for result in results {
            let path = result.expect("écriture concurrente");
            assert_eq!(std::fs::read(&path).expect("read"), expected);
        }
        // Écritures atomiques concurrentes vers une même destination.
        let dest = env.work.join("same.bin");
        std::thread::scope(|scope| {
            for i in 0..8u8 {
                let dest = &dest;
                scope.spawn(move || write_atomic(dest, &[i; 64]).expect("write_atomic"));
            }
        });
        assert_eq!(std::fs::read(&dest).expect("read").len(), 64);
    }

    #[test]
    fn reopening_an_attachment_reuses_the_file_or_a_new_folder() {
        let env = env();
        let path = copy_fixture(&env, "gmail-takeout-sample.mbox");
        let (ready, _) = open_ready(&env, &path);
        let first = env.state.write_attachment_to_temp(&ready.id, 2, 0).expect("temp");
        // Le fichier déjà ouvert (peut-être verrouillé par Acrobat sous Windows) n'est pas
        // réécrit : un marqueur posé dessus survit à la réouverture.
        let marker = std::fs::metadata(&first).expect("meta").modified().expect("mtime");
        let again = env.state.write_attachment_to_temp(&ready.id, 2, 0).expect("again");
        assert_eq!(again, first);
        assert_eq!(std::fs::metadata(&again).expect("meta").modified().expect("mtime"), marker);
        // Modifié par l'application qui l'a ouvert : une copie neuve, ailleurs.
        std::fs::write(&first, b"edited").expect("edit");
        let fresh = env.state.write_attachment_to_temp(&ready.id, 2, 0).expect("fresh");
        assert_ne!(fresh, first);
        assert_eq!(fresh.file_name(), first.file_name());
        assert_eq!(std::fs::read(&first).expect("read"), b"edited");
        assert!(std::fs::read(&fresh).expect("read").starts_with(b"%PDF"));
    }

    #[test]
    fn risky_attachments_need_confirmation_and_executables_are_refused() {
        let env = env();
        let id = ready_single(
            &env,
            "risky.mbox",
            None,
            &[
                attachment_part("facture.zip", "application/zip", b"PK\x03\x04"),
                attachment_part("facture.docm", "application/octet-stream", b"docm"),
                attachment_part("image.iso", "application/octet-stream", b"iso"),
                attachment_part("page.html", "text/html", b"<script>x</script>"),
                attachment_part("photo.jpg", "image/jpeg", b"\xff\xd8\xff"),
            ],
        );
        for index in [0, 1, 3] {
            let mut asked = None;
            let refused = env
                .state
                .write_attachment_to_temp_confirmed(&id, 0, index, |name| {
                    asked = Some(name.to_string());
                    false
                })
                .expect("refus");
            assert_eq!(refused, None, "pièce jointe {index}");
            assert!(asked.is_some(), "confirmation demandée pour {index}");
            assert!(env.state.write_attachment_to_temp(&id, 0, index).is_err());
            let accepted = env
                .state
                .write_attachment_to_temp_confirmed(&id, 0, index, |_| true)
                .expect("accepté")
                .expect("chemin");
            assert!(accepted.is_file());
        }
        // Image disque : jamais ouverte directement, même confirmée.
        assert!(
            env.state
                .write_attachment_to_temp_confirmed(&id, 0, 2, |_| true)
                .is_err()
        );
        // Image : ni refus ni question.
        let photo = env
            .state
            .write_attachment_to_temp_confirmed(&id, 0, 4, |_| panic!("pas de question"))
            .expect("photo");
        assert!(photo.is_some());
    }

    #[test]
    fn attachment_risk_covers_mountable_macro_and_shortcut_types() {
        for name in [
            "a.dmg", "a.iso", "a.img", "a.vhd", "a.vhdx", "a.msix", "a.appx", "a.appinstaller",
            "a.chm", "a.jnlp", "a.fileloc", "a.scptd", "a.xll", "a.library-ms", "a.search-ms",
            "a.diagcab", "a.wsb", "a.website", "a.xbap", "A.EXE", "a.exe.", "a.exe ",
            "invoice.pdf.exe",
        ] {
            assert_eq!(attachment_risk(name), AttachmentRisk::Blocked, "{name}");
            assert!(is_dangerous_filename(name), "{name}");
        }
        for name in [
            "a.zip", "a.docm", "a.xlsm", "a.pptm", "a.html", "a.svg", "a.mht", "a.cer", "a.cab",
            "a.one", "a.7z",
        ] {
            assert_eq!(attachment_risk(name), AttachmentRisk::Confirm, "{name}");
        }
        for name in ["a.pdf", "a.jpg", "a.png", "a.txt", "a.ics", "a.eml", "a.docx", "notes"] {
            assert_eq!(attachment_risk(name), AttachmentRisk::Safe, "{name}");
        }
    }

    #[test]
    fn sanitize_filename_neutralizes_bidi_and_invisible_characters() {
        let name = sanitize_filename(Some("photo\u{202E}gpj.iso"), "", 0);
        assert_eq!(name, "photo_gpj.iso");
        assert_eq!(attachment_risk(&name), AttachmentRisk::Blocked);
        assert_eq!(
            sanitize_filename(Some("a\u{200B}b\u{2066}c\u{FEFF}d\u{00AD}.pdf"), "", 0),
            "a_b_c_d_.pdf"
        );
        // Les lettres non latines restent intactes.
        assert_eq!(sanitize_filename(Some("فاتورة.pdf"), "", 0), "فاتورة.pdf");
    }

    #[test]
    fn inline_images_are_referenced_only_bounded_and_linear() {
        let env = env();
        const TOTAL: usize = 3_000;
        const REFERENCED: usize = 2_500;
        let mut html = String::from("<html><body>");
        for i in 0..REFERENCED {
            // Variantes de casse et d'encodage, comme le frontend les normalise.
            if i % 2 == 0 {
                html.push_str(&format!("<img src=\"cid:img{i}@x\">"));
            } else {
                html.push_str(&format!("<img src='CID:IMG{i}%40x'>"));
            }
        }
        html.push_str("</body></html>");
        let parts: Vec<(String, Vec<u8>)> = (0..TOTAL)
            .map(|i| {
                (
                    format!("Content-Type: image/png\nContent-ID: <img{i}@x>"),
                    b"\x89PNG\r\n\x1a\n".to_vec(),
                )
            })
            .collect();
        let id = ready_single(&env, "inline.mbox", Some(&html), &parts);

        let started = std::time::Instant::now();
        let detail = env.state.get_message(&id, 0).expect("message");
        let elapsed = started.elapsed();
        // Avant : une analyse complète du message par image (quadratique, ~40 s en release
        // pour 3 000 images).
        assert!(elapsed < Duration::from_secs(10), "get_message en {elapsed:?}");
        assert_eq!(detail.inline_images.len(), INLINE_IMAGES_MAX_COUNT);
        for image in &detail.inline_images {
            let n: usize = image
                .content_id
                .trim_start_matches("img")
                .trim_end_matches("@x")
                .parse()
                .expect("cid");
            assert!(n < REFERENCED, "image non référencée renvoyée : {}", image.content_id);
            assert!(image.data_url.starts_with("data:image/png;base64,"));
        }
    }

    #[test]
    fn inline_images_respect_total_budget_and_skip_unreferenced() {
        let env = env();
        let big = vec![7u8; INLINE_IMAGE_MAX_BYTES - 1024];
        let count = INLINE_IMAGES_TOTAL_MAX_BYTES / big.len() + 3;
        let mut html = String::new();
        for i in 0..count {
            html.push_str(&format!("<img src=\"cid:big{i}\">"));
        }
        let mut parts: Vec<(String, Vec<u8>)> = (0..count)
            .map(|i| (format!("Content-Type: image/png\nContent-ID: <big{i}>"), big.clone()))
            .collect();
        parts.push((
            "Content-Type: image/png\nContent-ID: <unused>".to_string(),
            b"png".to_vec(),
        ));
        let id = ready_single(&env, "budget.mbox", Some(&html), &parts);
        let detail = env.state.get_message(&id, 0).expect("message");
        let total: usize = detail
            .inline_images
            .iter()
            .map(|i| i.data_url.len())
            .sum();
        assert!(!detail.inline_images.is_empty());
        assert!(detail.inline_images.len() < count);
        assert!(total <= INLINE_IMAGES_TOTAL_MAX_BYTES / 3 * 4 + 4096 * count, "{total}");
        assert!(detail.inline_images.iter().all(|i| i.content_id != "unused"));
        // Sans HTML, aucune image inline n'est utile.
        let plain = ready_single(&env, "plain.mbox", None, &parts[..2]);
        assert!(env.state.get_message(&plain, 0).expect("plain").inline_images.is_empty());
    }

    #[test]
    fn displayed_bodies_are_cut_with_a_marker() {
        let text = "é".repeat(10);
        assert_eq!(truncate_text_body(text.clone(), 20), text);
        let cut = truncate_text_body(text, 7);
        assert_eq!(cut, format!("éé\u{e9}\n\n{TRUNCATION_MARKER}"));

        let html = "<p>abc</p><a href=\"https://x.fr/long\">lien</a>".to_string();
        assert_eq!(truncate_html_body(html.clone(), 1_000), html);
        // Coupé au milieu d'une balise : la balise entamée est retirée.
        assert_eq!(
            truncate_html_body(html.clone(), 20),
            format!("<p>abc</p>\n<p>{TRUNCATION_MARKER}</p>")
        );
        // Coupé dans du texte.
        assert_eq!(
            truncate_html_body(html, 12),
            format!("<p>abc</p>\n<p>{TRUNCATION_MARKER}</p>")
        );
        assert_eq!(
            truncate_html_body("<b>été</b>".to_string(), 5),
            format!("<b>é\n<p>{TRUNCATION_MARKER}</p>")
        );
    }

    #[test]
    fn huge_text_body_is_truncated_for_display_only() {
        let env = env();
        let line = format!("{} fin\n", "mot".repeat(60));
        let body = line.repeat(MAX_DISPLAYED_BODY_BYTES / line.len() + 1_000);
        assert!(body.len() > MAX_DISPLAYED_BODY_BYTES);
        let path = env.work.join("long-body.mbox");
        std::fs::write(
            &path,
            format!(
                "From a@example.com Mon Jan  8 09:15:00 2024\nFrom: A <a@example.com>\n\
                 Subject: long\n\n{body}"
            ),
        )
        .expect("write");
        let (ready, _) = open_ready(&env, &path);
        assert_eq!(ready.error_count, 0);
        let detail = env.state.get_message(&ready.id, 0).expect("message");
        let text = detail.text_body.expect("texte");
        assert!(text.len() <= MAX_DISPLAYED_BODY_BYTES + TRUNCATION_MARKER.len() + 2);
        assert!(text.ends_with(TRUNCATION_MARKER));
        assert!(text.starts_with(&line));
        // La source reste complète.
        assert!(env.state.raw_message(&ready.id, 0).expect("raw").len() > body.len());
    }

    #[test]
    fn oversized_message_is_indexed_from_its_head_and_counted_as_error() {
        let env = env();
        let path = env.work.join("huge.mbox");
        let attachment_lines = MAX_MESSAGE_BYTES / 77 + 50_000;
        {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path).expect("create"));
            write!(
                out,
                "From a@example.com Mon Jan  8 09:15:00 2024\n\
                 From: A <a@example.com>\n\
                 Subject: Archive volumineuse\n\
                 MIME-Version: 1.0\n\
                 Content-Type: multipart/mixed; boundary=\"B\"\n\n\
                 --B\nContent-Type: text/plain; charset=utf-8\n\nDébut du corps orchidée.\n\
                 --B\nContent-Type: application/octet-stream; name=\"gros.bin\"\n\
                 Content-Disposition: attachment; filename=\"gros.bin\"\n\
                 Content-Transfer-Encoding: base64\n\n"
            )
            .expect("write");
            let line = format!("{}\n", "A".repeat(76));
            for _ in 0..attachment_lines {
                out.write_all(line.as_bytes()).expect("write");
            }
            // Pièce jointe située entièrement après les 64 premiers Mio (LC-2).
            write!(
                out,
                "--B\nContent-Type: text/plain; name=\"fin.txt\"\n\
                 Content-Disposition: attachment; filename=\"fin.txt\"\n\n\
                 dernière pièce\n\
                 --B--\n\nFrom b@example.com Tue Jan  9 09:15:00 2024\n\
                 From: B <b@example.com>\nSubject: Suivant\n\nMessage suivant tulipe.\n"
            )
            .expect("write");
            out.flush().expect("flush");
        }
        let file_len = std::fs::metadata(&path).expect("meta").len();
        assert!(file_len > MAX_MESSAGE_BYTES as u64);
        let (ready, _) = open_ready(&env, &path);
        assert_eq!((ready.message_count, ready.error_count), (2, 1));
        let hit = env.state.search(&ready.id, "orchidée", 0, 10, None).expect("search");
        assert_eq!(hit.items.iter().map(|m| m.id).collect::<Vec<_>>(), vec![0]);
        // Taille réelle, pas celle de la partie analysée.
        assert!(hit.items[0].size > MAX_MESSAGE_BYTES as u64);
        // Positions exactes : le message suivant est intact.
        let next = env.state.search(&ready.id, "tulipe", 0, 10, None).expect("search");
        assert_eq!(next.items.iter().map(|m| m.id).collect::<Vec<_>>(), vec![1]);
        assert_eq!(
            env.state.get_message(&ready.id, 1).expect("message 1").summary.subject,
            "Suivant"
        );
        // Lecture bornée : en-têtes et début du corps disponibles.
        let detail = env.state.get_message(&ready.id, 0).expect("message 0");
        assert_eq!(detail.summary.subject, "Archive volumineuse");
        assert!(detail.text_body.as_deref().is_some_and(|t| t.contains("orchidée")));
        // LC-2 : troncature signalée ; pièces jointes listées sur le message entier (même
        // celles situées après la limite), avec leur taille réelle et des indices utilisables.
        assert!(detail.truncated);
        assert!(!env.state.get_message(&ready.id, 1).expect("message 1").truncated);
        let names: Vec<Option<&str>> =
            detail.attachments.iter().map(|a| a.filename.as_deref()).collect();
        assert_eq!(names, vec![Some("gros.bin"), Some("fin.txt")]);
        assert_eq!(detail.summary.attachment_count, 2);
        assert!(detail.summary.has_attachment);
        assert_eq!(detail.summary.attachment_names, vec!["gros.bin", "fin.txt"]);
        let (big, big_bytes) = env.state.attachment(&ready.id, 0, 0).expect("gros.bin");
        assert_eq!(detail.attachments[0].size, big_bytes.len() as u64);
        assert_eq!(big.size, detail.attachments[0].size);
        let (last, bytes) = env.state.attachment(&ready.id, 0, 1).expect("fin.txt");
        assert_eq!(last.filename.as_deref(), Some("fin.txt"));
        assert_eq!(String::from_utf8_lossy(&bytes).trim(), "dernière pièce");
    }

    #[test]
    fn cid_references_are_normalized_like_the_frontend() {
        let refs = cid_references(
            "<img src=\"cid:Foo%40Bar\"><img src='cid:<a@b>'> url(cid:css-1) cid: cid:%zz",
        );
        assert!(refs.contains("foo@bar"));
        assert!(refs.contains("a@b"));
        assert!(refs.contains("css-1"));
        assert!(refs.contains("%zz"));
        assert_eq!(normalize_cid(" <Foo@Bar> "), "foo@bar");
    }

    #[test]
    fn tampered_registry_ids_never_escape_the_index_folder() {
        let env = env();
        let victim = env.data.join("victime-precieuse");
        std::fs::create_dir_all(&victim).expect("mkdir");
        std::fs::write(victim.join("x"), b"x").expect("write");
        std::fs::create_dir_all(env.data.join(INDEXES_DIR)).expect("mkdir");
        let registry = serde_json::json!([
            {"id": "../victime-precieuse", "path": "/nonexistent.mbox", "size_bytes": 0,
             "modified_at": 0, "message_count": 0, "error_count": 0, "indexed_at": 0,
             "app_version": APP_VERSION},
            {"id": "/tmp", "path": "/nonexistent2.mbox", "size_bytes": 0,
             "modified_at": 0, "message_count": 0, "error_count": 0, "indexed_at": 0,
             "app_version": APP_VERSION},
        ]);
        std::fs::write(env.data.join(REGISTRY_FILE), registry.to_string()).expect("write");
        let state = AppState::load(env.data.clone());
        assert!(state.list().is_empty());
        assert!(matches!(
            state.remove("../victime-precieuse"),
            Err(AppError::MailboxNotFound(_))
        ));
        assert!(victim.join("x").is_file());
        assert!(is_valid_mailbox_id("0123456789abcdef"));
        assert!(!is_valid_mailbox_id("0123456789ABCDEF"));
        assert!(!is_valid_mailbox_id("0123456789abcde"));
        assert!(!is_valid_mailbox_id("../../../../etc"));
    }

    #[test]
    fn reindex_keeps_previous_index_until_replaced_and_after_cancel() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 20_000);
        let (ready, _) = open_ready(&env, &path);
        let collector = Arc::new(Collector::default());
        let info = env.state.reindex(&ready.id, collector.clone()).expect("reindex");
        // Fichier inchangé : l'index courant reste consultable pendant la reconstruction.
        assert_eq!(info.status, MailboxStatus::Ready);
        assert!(info.progress.is_some());
        assert_eq!(
            env.state.search(&ready.id, "", 0, 0, None).expect("search").total,
            20_000
        );
        env.state.cancel(&ready.id).expect("cancel");
        let done = collector.wait_mailbox(|m| m.id == ready.id);
        assert_eq!(done.status, MailboxStatus::Ready, "{done:?}");
        assert!(done.progress.is_none());
        assert_eq!(done.message_count, 20_000);
        assert_eq!(
            env.state.search(&ready.id, "", 0, 0, None).expect("search").total,
            20_000
        );
        assert!(env.state.index_dir(&ready.id).join(crate::index::indexer::META_FILE).is_file());
        assert!(!env.state.staging_dir(&ready.id).exists());
        // Redémarrage : l'index conservé est réutilisé tel quel.
        let restored = AppState::load(env.data.clone());
        assert_eq!(restored.list().pop().map(|m| m.status), Some(MailboxStatus::Ready));

        // Réindexation menée à terme : nouvel index en place, dossier temporaire supprimé.
        let collector = Arc::new(Collector::default());
        env.state.reindex(&ready.id, collector.clone()).expect("reindex");
        let again = collector.wait_mailbox(|m| m.id == ready.id);
        assert_eq!((again.status, again.message_count), (MailboxStatus::Ready, 20_000));
        assert!(again.progress.is_none());
        assert!(!env.state.staging_dir(&ready.id).exists());
        assert_eq!(
            env.state.search(&ready.id, "", 0, 0, None).expect("search").total,
            20_000
        );
    }

    #[test]
    fn file_modified_or_deleted_at_runtime_becomes_stale_or_missing() {
        let env = env();
        let status_events = Arc::new(Collector::default());
        env.state.set_status_emitter(status_events.clone());
        let stale_path = copy_fixture(&env, "dates.mbox");
        let missing_path = copy_fixture(&env, "crlf.mbox");
        let (stale, _) = open_ready(&env, &stale_path);
        let (missing, _) = open_ready(&env, &missing_path);

        let mut data = std::fs::read(&stale_path).expect("read");
        data.extend_from_slice(b"\nFrom a@b Mon Jan  8 09:15:00 2024\nSubject: new\n\nhello\n");
        std::fs::write(&stale_path, &data).expect("write");
        assert!(env.state.get_message(&stale.id, 0).is_err());
        let event = status_events.wait_mailbox(|m| m.id == stale.id);
        assert_eq!(event.status, MailboxStatus::Stale);
        assert_eq!(event.status_message.as_deref(), Some(MSG_MODIFIED));
        assert_eq!(event.size_bytes, data.len() as u64);

        std::fs::remove_file(&missing_path).expect("rm");
        assert!(env.state.raw_message(&missing.id, 0).is_err());
        let event = status_events.wait_mailbox(|m| m.id == missing.id);
        assert_eq!(event.status, MailboxStatus::Missing);

        let statuses: HashMap<String, MailboxStatus> =
            env.state.list().into_iter().map(|m| (m.id, m.status)).collect();
        assert_eq!(statuses[&stale.id], MailboxStatus::Stale);
        assert_eq!(statuses[&missing.id], MailboxStatus::Missing);
        // Persisté : même état après redémarrage.
        let restored: HashMap<String, MailboxStatus> = AppState::load(env.data.clone())
            .list()
            .into_iter()
            .map(|m| (m.id, m.status))
            .collect();
        assert_eq!(restored[&stale.id], MailboxStatus::Stale);
        assert_eq!(restored[&missing.id], MailboxStatus::Missing);
    }

    /// Émetteur qui panique à la première progression d'indexation (bogue simulé).
    #[derive(Default)]
    struct PanickingEmitter {
        inner: Collector,
    }

    impl Emitter for PanickingEmitter {
        fn emit_progress(&self, progress: &IndexingProgress) {
            if progress.phase == IndexingPhase::Indexing {
                panic!("émetteur défaillant");
            }
            self.inner.emit_progress(progress);
        }
        fn emit_mailbox(&self, mailbox: &MailboxInfo) {
            self.inner.emit_mailbox(mailbox);
        }
    }

    #[test]
    fn panic_in_indexing_job_ends_in_error_instead_of_stuck_indexing() {
        let env = env();
        let path = env.work.join("big.mbox");
        write_synthetic(&path, 5_000);
        let emitter = Arc::new(PanickingEmitter::default());
        let info = env.state.open_mailbox(&path, emitter.clone()).expect("open");
        let done = emitter.inner.wait_mailbox(|m| m.id == info.id);
        assert_eq!(done.status, MailboxStatus::Error);
        assert_eq!(done.status_message.as_deref(), Some(MSG_INTERNAL));
        assert!(!env.state.staging_dir(&info.id).exists());
        // Débloquée : une réouverture relance l'indexation.
        let collector = Arc::new(Collector::default());
        let again = env.state.open_mailbox(&path, collector.clone()).expect("reopen");
        assert_eq!(again.status, MailboxStatus::Indexing);
        assert_eq!(
            collector.wait_mailbox(|m| m.id == info.id).status,
            MailboxStatus::Ready
        );
    }

    #[test]
    fn canonicalization_failure_falls_back_to_absolute_path() {
        let env = env();
        let path = copy_fixture(&env, "dates.mbox");
        let failing = |_: &Path| -> std::io::Result<PathBuf> {
            Err(std::io::Error::other("GetFinalPathNameByHandleW non pris en charge"))
        };
        let resolved = canonical_path_with(&path, failing).expect("repli");
        assert!(resolved.is_absolute());
        assert!(resolved.is_file());
        assert!(canonical_path_with(&env.work.join("absent.mbox"), failing).is_err());
    }

    #[test]
    fn instance_lock_is_exclusive_until_released() {
        let env = env();
        let first = acquire_instance_lock(&env.data).expect("premier verrou");
        assert!(acquire_instance_lock(&env.data).is_err());
        drop(first);
        assert!(acquire_instance_lock(&env.data).is_ok());
    }

    #[test]
    fn data_dir_migration_moves_registry_and_indexes_once() {
        let env = env();
        let path = copy_fixture(&env, "dates.mbox");
        let (ready, _) = open_ready(&env, &path);
        let new_dir = env.work.join("local");
        migrate_data_dir(&[env.work.join("absent"), env.data.clone()], &new_dir);
        assert!(new_dir.join(REGISTRY_FILE).is_file());
        assert!(!env.data.join(REGISTRY_FILE).exists());
        let migrated = AppState::load(new_dir.clone());
        let info = migrated.list().pop().expect("mailbox");
        assert_eq!((info.id.as_str(), info.status), (ready.id.as_str(), MailboxStatus::Ready));
        // Déjà migré : sans effet.
        std::fs::write(env.data.join(REGISTRY_FILE), b"[]").expect("write");
        migrate_data_dir(std::slice::from_ref(&env.data), &new_dir);
        assert!(env.data.join(REGISTRY_FILE).is_file());
        assert_eq!(AppState::load(new_dir).list().len(), 1);
    }

    #[test]
    fn orphan_indexes_are_cleaned_only_with_a_trusted_registry() {
        let env = env();
        let path = copy_fixture(&env, "dates.mbox");
        let (ready, _) = open_ready(&env, &path);
        let indexes = env.data.join(INDEXES_DIR);
        for orphan in ["0123456789abcdef", "0123456789abcdef.staging", "x.old"] {
            std::fs::create_dir_all(indexes.join(orphan)).expect("mkdir");
        }
        // Registre illisible : on ne touche à rien.
        let registry = std::fs::read(env.data.join(REGISTRY_FILE)).expect("registry");
        std::fs::write(env.data.join(REGISTRY_FILE), b"{corrupt").expect("write");
        AppState::load(env.data.clone()).cleanup_orphan_indexes();
        assert!(indexes.join("0123456789abcdef").is_dir());
        assert!(env.state.index_dir(&ready.id).is_dir());

        std::fs::write(env.data.join(REGISTRY_FILE), registry).expect("write");
        let state = AppState::load(env.data.clone());
        state.cleanup_orphan_indexes();
        let remaining: Vec<String> = std::fs::read_dir(&indexes)
            .expect("ls")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining, vec![ready.id.clone()]);
        assert_eq!(state.list().pop().map(|m| m.status), Some(MailboxStatus::Ready));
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
