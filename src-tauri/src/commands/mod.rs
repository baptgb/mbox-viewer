//! Commandes Tauri exposées au frontend. Fines : validation, délégation à `state`/`index`/`mbox`,
//! émission d'événements. Contrat détaillé : `docs/contracts.md`.
//!
//! Toute opération potentiellement longue (accès disque, index, analyse MIME) s'exécute dans
//! `spawn_blocking` pour ne jamais bloquer le runtime IPC.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_opener::OpenerExt;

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

#[tauri::command]
pub async fn list_mailboxes(state: State<'_, AppState>) -> Result<Vec<MailboxInfo>> {
    Ok(state.list())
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

#[tauri::command]
pub async fn save_attachment(
    state: State<'_, AppState>,
    mailbox_id: String,
    id: u64,
    attachment_index: usize,
    dest_path: String,
) -> Result<()> {
    if dest_path.trim().is_empty() {
        return Err(AppError::Other("chemin de destination vide".to_string()));
    }
    let state = state.inner().clone();
    blocking(move || state.save_attachment(&mailbox_id, id, attachment_index, &PathBuf::from(dest_path))).await
}

/// Écrit la pièce jointe dans un fichier temporaire et l'ouvre avec l'application par défaut.
#[tauri::command]
pub async fn open_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    mailbox_id: String,
    id: u64,
    attachment_index: usize,
) -> Result<()> {
    let state = state.inner().clone();
    blocking(move || {
        let path = state.write_attachment_to_temp(&mailbox_id, id, attachment_index)?;
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| AppError::Other(format!("ouverture de {} impossible : {e}", path.display())))
    })
    .await
}

#[tauri::command]
pub async fn suggest_senders(state: State<'_, AppState>, mailbox_id: String, prefix: String) -> Result<Vec<Suggestion>> {
    let state = state.inner().clone();
    blocking(move || state.suggest(&mailbox_id, &prefix)).await
}
