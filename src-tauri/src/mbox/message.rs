//! Analyse MIME d'un message brut (mail-parser) vers une structure normalisée.
//!
//! Contrat :
//! - `parse_message` ne retourne jamais d'erreur : un message illisible donne une
//!   `ParsedMessage` dégradée (champs vides, `subject = None`) — l'appelant décide quoi faire.
//! - La ligne d'enveloppe `From ` en tête de `raw` est retirée avant l'analyse ; sa date
//!   (asctime) sert de repli pour `date` si l'en-tête `Date:` est absent/invalide.
//! - Dé-échappement mboxrd : les lignes `>From `, `>>From `… perdent un `>`.
//! - `date` est en secondes Unix UTC. `text_body` = concaténation des parties `text/plain`
//!   (séparées par `\n`) ; si aucune, dérivé de `html_body` via conversion HTML→texte.
//! - `labels` = en-tête `X-Gmail-Labels` découpé sur `,`, trim, dédoublonné, ordre conservé.
//! - Les adresses sont décodées (RFC 2047) ; `address` est en minuscules.
//! - `attachments` liste, dans l'ordre d'apparition, toutes les parties non-corps
//!   (pièces jointes et images inline avec `content_id`) ; `index` = position dans ce Vec.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::error::Result;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: Option<String>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub index: usize,
    pub filename: Option<String>,
    pub mime_type: String,
    pub size: u64,
    pub content_id: Option<String>,
    pub is_inline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedMessage {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// Valeur de `X-GM-THRID` si présente (export Gmail).
    pub gmail_thread_id: Option<String>,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub subject: Option<String>,
    /// Secondes Unix UTC (en-tête Date, sinon date d'enveloppe).
    pub date: Option<i64>,
    pub date_raw: Option<String>,
    pub labels: Vec<String>,
    pub text_body: Option<String>,
    pub html_body: Option<String>,
    pub attachments: Vec<Attachment>,
    /// Tous les en-têtes, décodés, dans l'ordre du message.
    pub headers: Vec<Header>,
    /// Taille du message brut en octets.
    pub size: u64,
}

/// Retire un niveau de `>` devant les lignes `>From ` (mboxrd). Retourne `Borrowed` si rien à faire.
pub fn unescape_mboxrd(raw: &[u8]) -> Cow<'_, [u8]> {
    let _ = raw;
    todo!("mbox::message::unescape_mboxrd")
}

/// Analyse un message brut (enveloppe `From ` optionnelle en tête). Ne retourne jamais d'erreur.
pub fn parse_message(raw: &[u8]) -> ParsedMessage {
    let _ = raw;
    todo!("mbox::message::parse_message")
}

/// Décode la pièce jointe `index` (position dans `ParsedMessage::attachments`).
pub fn attachment_bytes(raw: &[u8], index: usize) -> Result<(Attachment, Vec<u8>)> {
    let _ = (raw, index);
    todo!("mbox::message::attachment_bytes")
}
