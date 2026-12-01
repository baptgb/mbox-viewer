//! Commandes Tauri exposées au frontend. Fines : validation, délégation à `state`/`index`/`mbox`,
//! émission d'événements. Contrat détaillé : `docs/contracts.md`.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::error::Result;
use crate::index::{MessageSummary, SearchResponse, SortOrder, Suggestion};
use crate::mbox::{Address, Attachment, Header};
use crate::state::{AppState, MailboxInfo};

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

/// Enregistre la mailbox et lance l'indexation si nécessaire. Retourne l'état immédiat.
#[tauri::command]
pub async fn open_mailbox(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<MailboxInfo> {
    let _ = (app, state, path);
    todo!("commands::open_mailbox")
}

#[tauri::command]
pub async fn list_mailboxes(state: State<'_, AppState>) -> Result<Vec<MailboxInfo>> {
    let _ = state;
    todo!("commands::list_mailboxes")
}

/// Oublie la mailbox et supprime son index.
#[tauri::command]
pub async fn remove_mailbox(state: State<'_, AppState>, mailbox_id: String) -> Result<()> {
    let _ = (state, mailbox_id);
    todo!("commands::remove_mailbox")
}

#[tauri::command]
pub async fn reindex_mailbox(app: AppHandle, state: State<'_, AppState>, mailbox_id: String) -> Result<MailboxInfo> {
    let _ = (app, state, mailbox_id);
    todo!("commands::reindex_mailbox")
}

#[tauri::command]
pub async fn cancel_indexing(state: State<'_, AppState>, mailbox_id: String) -> Result<()> {
    let _ = (state, mailbox_id);
    todo!("commands::cancel_indexing")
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
    let _ = (state, mailbox_id, query, offset, limit, sort);
    todo!("commands::search")
}

#[tauri::command]
pub async fn get_message(state: State<'_, AppState>, mailbox_id: String, id: u64) -> Result<MessageDetail> {
    let _ = (state, mailbox_id, id);
    todo!("commands::get_message")
}

/// Source brute du message (UTF-8 lossy), enveloppe incluse.
#[tauri::command]
pub async fn get_raw_message(state: State<'_, AppState>, mailbox_id: String, id: u64) -> Result<String> {
    let _ = (state, mailbox_id, id);
    todo!("commands::get_raw_message")
}

#[tauri::command]
pub async fn save_attachment(
    state: State<'_, AppState>,
    mailbox_id: String,
    id: u64,
    attachment_index: usize,
    dest_path: String,
) -> Result<()> {
    let _ = (state, mailbox_id, id, attachment_index, dest_path);
    todo!("commands::save_attachment")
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
    let _ = (app, state, mailbox_id, id, attachment_index);
    todo!("commands::open_attachment")
}

#[tauri::command]
pub async fn suggest_senders(state: State<'_, AppState>, mailbox_id: String, prefix: String) -> Result<Vec<Suggestion>> {
    let _ = (state, mailbox_id, prefix);
    todo!("commands::suggest_senders")
}
