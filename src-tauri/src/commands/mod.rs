//! Commandes Tauri exposées au frontend. Fines : validation, délégation à `state`/`index`/`mbox`,
//! émission d'événements. Contrat détaillé : `docs/contracts.md`.
//!
//! Toute opération potentiellement longue (accès disque, index, analyse MIME) s'exécute dans
//! `spawn_blocking` pour ne jamais bloquer le runtime IPC.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use crate::annotations::AnnotationsView;
use crate::error::{AppError, Result};
use crate::index::indexer::IndexingProgress;
use crate::index::{MessageSummary, SearchResponse, SortOrder, Suggestion};
use crate::mbox::{Address, Attachment, Header};
use crate::state::{AppState, Emitter, MailboxInfo};

/// Événement `indexing-progress` (payload `IndexingProgress`).
pub const EVENT_INDEXING_PROGRESS: &str = "indexing-progress";
/// Événement `mailbox-updated` (payload `MailboxInfo`).
pub const EVENT_MAILBOX_UPDATED: &str = "mailbox-updated";
/// Événement `open-files` (payload `string[]`).
pub const EVENT_OPEN_FILES: &str = "open-files";

/// Message complet pour le volet de lecture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageDetail {
    pub summary: MessageSummary,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub date_raw: Option<String>,
    pub headers: Vec<Header>,
    pub text_body: Option<String>,
    /// HTML brut (non assaini : le frontend passe par DOMPurify + iframe sandbox).
    pub html_body: Option<String>,
    pub attachments: Vec<Attachment>,
    /// Images inline (`cid:`) encodées en data URI, limitées à 2 Mo chacune.
    pub inline_images: Vec<InlineImage>,
    /// Autres messages du même fil (date croissante), le message courant inclus.
    pub thread: Vec<MessageSummary>,
    /// Message de plus de `mbox::MAX_MESSAGE_BYTES` (64 Mio) : en-têtes, corps et images inline
    /// ne proviennent que de son début (l'UI le signale). `attachments` est lu sur le message
    /// entier tant qu'il ne dépasse pas `state::MAX_ATTACHMENT_SCAN_BYTES`.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineImage {
    pub content_id: String,
    pub mime_type: String,
    pub data_url: String,
}

/// Les événements partent vers toutes les fenêtres de l'application.
impl<R: Runtime> Emitter for AppHandle<R> {
    fn emit_progress(&self, progress: &IndexingProgress) {
        if let Err(e) = tauri::Emitter::emit(self, EVENT_INDEXING_PROGRESS, progress) {
            log::warn!("émission de {EVENT_INDEXING_PROGRESS} impossible : {e}");
        }
    }

    fn emit_mailbox(&self, mailbox: &MailboxInfo) {
        if let Err(e) = tauri::Emitter::emit(self, EVENT_MAILBOX_UPDATED, mailbox) {
            log::warn!("émission de {EVENT_MAILBOX_UPDATED} impossible : {e}");
        }
    }
}

/// Fichiers à ouvrir reçus du système (argv, seconde instance, `RunEvent::Opened`) avant que
/// le frontend n'écoute `open-files`. Le frontend branche ses écouteurs puis appelle
/// `list_mailboxes` : cet appel marque le frontend prêt et déclenche l'émission des chemins
/// en attente ; ensuite, les nouveaux chemins sont émis immédiatement.
#[derive(Debug, Default)]
pub struct PendingOpenFiles {
    inner: Mutex<PendingInner>,
}

#[derive(Debug, Default)]
struct PendingInner {
    frontend_ready: bool,
    paths: Vec<String>,
}

impl PendingOpenFiles {
    /// Ajoute des chemins ; retourne ceux à émettre tout de suite si le frontend est prêt.
    pub fn push(&self, paths: Vec<String>) -> Option<Vec<String>> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.frontend_ready {
            return Some(paths);
        }
        for path in paths {
            if !inner.paths.contains(&path) {
                inner.paths.push(path);
            }
        }
        None
    }

    /// Marque le frontend prêt et retourne (en les retirant) les chemins en attente.
    pub fn mark_ready(&self) -> Vec<String> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.frontend_ready = true;
        std::mem::take(&mut inner.paths)
    }
}

/// Émet `open-files` (chemins en attente si le frontend n'écoute pas encore).
pub fn queue_open_files<R: Runtime>(app: &AppHandle<R>, pending: &PendingOpenFiles, paths: &[PathBuf]) {
    let payload: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if payload.is_empty() {
        return;
    }
    if let Some(now) = pending.push(payload) {
        emit_open_files(app, now);
    }
}

fn emit_open_files<R: Runtime>(app: &AppHandle<R>, paths: Vec<String>) {
    if let Err(e) = tauri::Emitter::emit(app, EVENT_OPEN_FILES, paths) {
        log::warn!("émission de {EVENT_OPEN_FILES} impossible : {e}");
    }
}

/// Exécute `f` sur le pool de threads bloquants du runtime.
async fn blocking<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Other(format!("tâche interrompue : {e}")))?
}

fn emitter_for<R: Runtime>(app: &AppHandle<R>) -> Arc<dyn Emitter> {
    Arc::new(app.clone())
}

/// Enregistre la mailbox et lance l'indexation si nécessaire. Retourne l'état immédiat.
#[tauri::command]
pub async fn open_mailbox(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<MailboxInfo> {
    let state = state.inner().clone();
    let emitter = emitter_for(&app);
    blocking(move || state.open_mailbox(Path::new(&path), emitter)).await
}

/// Liste des mailboxes. Premier appel du frontend (écouteurs branchés) : les fichiers reçus
/// du système avant son chargement sont alors émis via `open-files`.
#[tauri::command]
pub async fn list_mailboxes(
    app: AppHandle,
    state: State<'_, AppState>,
    pending: State<'_, PendingOpenFiles>,
) -> Result<Vec<MailboxInfo>> {
    let list = state.list();
    let paths = pending.mark_ready();
    if !paths.is_empty() {
        emit_open_files(&app, paths);
    }
    Ok(list)
}

/// Oublie la mailbox et supprime son index.
#[tauri::command]
pub async fn remove_mailbox(state: State<'_, AppState>, mailbox_id: String) -> Result<()> {
    let state = state.inner().clone();
    blocking(move || state.remove(&mailbox_id)).await
}

#[tauri::command]
pub async fn reindex_mailbox(app: AppHandle, state: State<'_, AppState>, mailbox_id: String) -> Result<MailboxInfo> {
    let state = state.inner().clone();
    let emitter = emitter_for(&app);
    blocking(move || state.reindex(&mailbox_id, emitter)).await
}

#[tauri::command]
pub async fn cancel_indexing(state: State<'_, AppState>, mailbox_id: String) -> Result<()> {
    state.cancel(&mailbox_id)
}

#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    mailbox_id: String,
    query: String,
    offset: usize,
    limit: usize,
    sort: Option<SortOrder>,
) -> Result<SearchResponse> {
    let state = state.inner().clone();
    blocking(move || state.search(&mailbox_id, &query, offset, limit, sort)).await
}

#[tauri::command]
pub async fn get_message(state: State<'_, AppState>, mailbox_id: String, id: u64) -> Result<MessageDetail> {
    let state = state.inner().clone();
    blocking(move || state.get_message(&mailbox_id, id)).await
}

/// Source brute du message (UTF-8 lossy), enveloppe incluse.
#[tauri::command]
pub async fn get_raw_message(state: State<'_, AppState>, mailbox_id: String, id: u64) -> Result<String> {
    let state = state.inner().clone();
    blocking(move || state.raw_message(&mailbox_id, id)).await
}

/// Enregistre une pièce jointe : dialogue natif « Enregistrer sous » ouvert ici (dossier
/// Téléchargements, nom assaini), jamais un chemin fourni par la webview (SEC-10).
/// Retourne le chemin écrit, ou `None` si l'utilisateur annule. Le dialogue est rattaché à la
/// fenêtre appelante (feuille modale sous macOS, fenêtre propriétaire sous Windows).
#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    mailbox_id: String,
    id: u64,
    attachment_index: usize,
) -> Result<Option<String>> {
    let state = state.inner().clone();
    blocking(move || {
        let choose = |name: &str| ask_save_path(&app, &window, name);
        let written = state.save_attachment(&mailbox_id, id, attachment_index, choose)?;
        Ok(written.map(|path| path.to_string_lossy().into_owned()))
    })
    .await
}

/// Dialogue natif « Enregistrer sous », modal pour `parent` (appel bloquant : hors thread
/// principal uniquement).
fn ask_save_path<R: Runtime>(
    app: &AppHandle<R>,
    parent: &WebviewWindow<R>,
    file_name: &str,
) -> Option<PathBuf> {
    let title = if crate::locale::is_french() {
        "Enregistrer la pièce jointe"
    } else {
        "Save attachment"
    };
    let mut dialog = app
        .dialog()
        .file()
        .set_parent(parent)
        .set_title(title)
        .set_file_name(file_name)
        .set_can_create_directories(true);
    match app.path().download_dir() {
        Ok(dir) => dialog = dialog.set_directory(dir),
        Err(e) => log::debug!("dossier Téléchargements introuvable : {e}"),
    }
    let picked = dialog.blocking_save_file()?;
    match picked.into_path() {
        Ok(path) => Some(path),
        Err(e) => {
            log::warn!("chemin d'enregistrement inutilisable : {e}");
            None
        }
    }
}

/// Écrit la pièce jointe dans un fichier temporaire et l'ouvre avec l'application par défaut.
/// Types exécutables : refusés ; types à risque (archives, macros, HTML…) : confirmation
/// par un dialogue natif (refus → rien n'est ouvert, pas d'erreur).
#[tauri::command]
pub async fn open_attachment(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    mailbox_id: String,
    id: u64,
    attachment_index: usize,
) -> Result<()> {
    let state = state.inner().clone();
    blocking(move || {
        let confirm = |name: &str| confirm_risky_open(&app, &window, name);
        let Some(path) =
            state.write_attachment_to_temp_confirmed(&mailbox_id, id, attachment_index, confirm)?
        else {
            log::info!("ouverture de la pièce jointe {attachment_index} du message {id} annulée");
            return Ok(());
        };
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| AppError::Other(format!("ouverture de {} impossible : {e}", path.display())))
    })
    .await
}

/// Demande confirmation avant d'ouvrir un fichier à risque, dialogue modal pour `parent`
/// (appel bloquant : hors thread principal uniquement).
fn confirm_risky_open<R: Runtime>(app: &AppHandle<R>, parent: &WebviewWindow<R>, name: &str) -> bool {
    let (title, message, open, cancel) = if crate::locale::is_french() {
        (
            "Ouvrir la pièce jointe ?",
            format!(
                "« {name} » peut contenir du contenu actif (macros, scripts, fichiers \
                 exécutables). Ne l'ouvrez que si vous faites confiance à l'expéditeur."
            ),
            "Ouvrir",
            "Annuler",
        )
    } else {
        (
            "Open attachment?",
            format!(
                "“{name}” may contain active content (macros, scripts, executable files). \
                 Only open it if you trust the sender."
            ),
            "Open",
            "Cancel",
        )
    };
    app.dialog()
        .message(message)
        .parent(parent)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            open.to_string(),
            cancel.to_string(),
        ))
        .blocking_show()
}

#[tauri::command]
pub async fn suggest_senders(state: State<'_, AppState>, mailbox_id: String, prefix: String) -> Result<Vec<Suggestion>> {
    let state = state.inner().clone();
    blocking(move || state.suggest(&mailbox_id, &prefix)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_open_files_are_held_until_frontend_is_ready() {
        let pending = PendingOpenFiles::default();
        assert_eq!(pending.push(vec!["/a.mbox".into()]), None);
        assert_eq!(pending.push(vec!["/b.mbox".into(), "/a.mbox".into()]), None);
        assert_eq!(pending.mark_ready(), vec!["/a.mbox".to_string(), "/b.mbox".to_string()]);
        // Ensuite : émission immédiate, plus rien en attente.
        assert_eq!(
            pending.push(vec!["/c.mbox".into()]),
            Some(vec!["/c.mbox".to_string()])
        );
        assert!(pending.mark_ready().is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// Annotations (dossiers virtuels, tags) — spec docs/superpowers/specs/2026-12-01-annotations-design.md
// Toutes les mutations retournent la vue à jour.

#[tauri::command]
pub async fn get_annotations(state: State<'_, AppState>, mailbox_id: String) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.get_annotations(&mailbox_id)).await
}

#[tauri::command]
pub async fn create_tag(state: State<'_, AppState>, mailbox_id: String, name: String, color: u8) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.create_tag(&mailbox_id, &name, color)).await
}

#[tauri::command]
pub async fn update_tag(
    state: State<'_, AppState>,
    mailbox_id: String,
    tag_id: String,
    name: Option<String>,
    color: Option<u8>,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.update_tag(&mailbox_id, &tag_id, name.as_deref(), color)).await
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, mailbox_id: String, tag_id: String) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.delete_tag(&mailbox_id, &tag_id)).await
}

#[tauri::command]
pub async fn create_folder(
    state: State<'_, AppState>,
    mailbox_id: String,
    name: String,
    query: Option<String>,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.create_folder(&mailbox_id, &name, query.as_deref())).await
}

#[tauri::command]
pub async fn rename_folder(
    state: State<'_, AppState>,
    mailbox_id: String,
    folder_id: String,
    name: String,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.rename_folder(&mailbox_id, &folder_id, &name)).await
}

#[tauri::command]
pub async fn delete_folder(state: State<'_, AppState>, mailbox_id: String, folder_id: String) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.delete_folder(&mailbox_id, &folder_id)).await
}

/// Applique (`add`) et retire (`remove`) des tags sur un lot de messages.
#[tauri::command]
pub async fn set_message_tags(
    state: State<'_, AppState>,
    mailbox_id: String,
    ids: Vec<u64>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.set_message_tags(&mailbox_id, &ids, &add, &remove)).await
}

#[tauri::command]
pub async fn add_to_folder(
    state: State<'_, AppState>,
    mailbox_id: String,
    folder_id: String,
    ids: Vec<u64>,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.add_to_folder(&mailbox_id, &folder_id, &ids)).await
}

#[tauri::command]
pub async fn remove_from_folder(
    state: State<'_, AppState>,
    mailbox_id: String,
    folder_id: String,
    ids: Vec<u64>,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.remove_from_folder(&mailbox_id, &folder_id, &ids)).await
}

/// Exécute `query` pour TOUS ses résultats (plafond `annotations::FOLDER_ADD_CAP`) et les ajoute au dossier.
#[tauri::command]
pub async fn add_search_to_folder(
    state: State<'_, AppState>,
    mailbox_id: String,
    folder_id: String,
    query: String,
) -> Result<AnnotationsView> {
    let state = state.inner().clone();
    blocking(move || state.add_search_to_folder(&mailbox_id, &folder_id, &query)).await
}
