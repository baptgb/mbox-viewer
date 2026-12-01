//! Index plein texte tantivy d'une mailbox : schéma, écriture, recherche, facettes.
//!
//! Schéma et tokenizers : spec §4. Traduction AST → requête tantivy : spec §3.2.
//! Les méthodes publiques ci-dessous constituent le contrat utilisé par `indexer`, `state`
//! et `commands`. La structure interne de `MailboxIndex` / `IndexWriterHandle` est libre.

pub mod indexer;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::mbox::{Address, ParsedMessage};
use crate::query::Query;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    DateDesc,
    DateAsc,
    Relevance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    pub offset: usize,
    pub limit: usize,
    pub sort: SortOrder,
    /// Générer un extrait surligné (`snippet`) pour chaque résultat.
    pub with_snippets: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions { offset: 0, limit: 50, sort: SortOrder::DateDesc, with_snippets: true }
    }
}

/// Résumé d'un message pour la liste (tout vient des champs stockés de l'index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSummary {
    pub id: u64,
    pub message_id: Option<String>,
    pub thread_id: String,
    /// Secondes Unix UTC ; `None` si inconnue.
    pub date: Option<i64>,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    /// 160 premiers caractères du corps texte (sans surlignage).
    pub preview: String,
    /// Extrait surligné : texte échappé HTML, correspondances dans `<b>…</b>`. `None` si non demandé
    /// ou si aucun terme ne correspond dans le corps.
    pub snippet: Option<String>,
    pub has_attachment: bool,
    pub attachment_count: u32,
    pub attachment_names: Vec<String>,
    pub labels: Vec<String>,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResponse {
    /// Nombre total de correspondances (pas seulement la page).
    pub total: u64,
    pub items: Vec<MessageSummary>,
    /// Termes à surligner côté UI (issus de `Query::highlight_terms`).
    pub highlight_terms: Vec<String>,
    pub warnings: Vec<String>,
    pub took_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelCount {
    pub label: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub value: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IndexStats {
    pub num_docs: u64,
    pub date_min: Option<i64>,
    pub date_max: Option<i64>,
}

/// Message prêt à être indexé.
#[derive(Debug, Clone)]
pub struct IndexedMessage {
    pub id: u64,
    pub offset: u64,
    pub length: u64,
    pub parsed: ParsedMessage,
}

/// Identifiant de fil : `X-GM-THRID`, sinon première entrée de `References`, sinon
/// `In-Reply-To`, sinon `Message-ID`, sinon `"msg-<fallback_id>"`. Normalisé (sans `<>`, trim).
pub fn compute_thread_id(parsed: &ParsedMessage, fallback_id: u64) -> String {
    let _ = (parsed, fallback_id);
    todo!("index::compute_thread_id")
}

/// Index tantivy d'une mailbox (ouvert en lecture ; `writer()` pour écrire).
pub struct MailboxIndex {
    _private: (),
}

impl MailboxIndex {
    /// Crée un index vide dans `dir` (le vide s'il existe).
    pub fn create(dir: &Path) -> Result<Self> {
        let _ = dir;
        todo!("index::MailboxIndex::create")
    }

    /// Ouvre un index existant.
    pub fn open(dir: &Path) -> Result<Self> {
        let _ = dir;
        todo!("index::MailboxIndex::open")
    }

    /// Obtient un writer (un seul à la fois par index).
    pub fn writer(&self, heap_bytes: usize) -> Result<IndexWriterHandle> {
        let _ = heap_bytes;
        todo!("index::MailboxIndex::writer")
    }

    /// Recharge le reader après un commit externe.
    pub fn reload(&self) -> Result<()> {
        todo!("index::MailboxIndex::reload")
    }

    pub fn search(&self, query: &Query, opts: &SearchOptions) -> Result<SearchResponse> {
        let _ = (query, opts);
        todo!("index::MailboxIndex::search")
    }

    pub fn summary(&self, id: u64) -> Result<Option<MessageSummary>> {
        let _ = id;
        todo!("index::MailboxIndex::summary")
    }

    /// `(offset, length)` du message dans le fichier mbox.
    pub fn location(&self, id: u64) -> Result<Option<(u64, u64)>> {
        let _ = id;
        todo!("index::MailboxIndex::location")
    }

    /// Messages d'un fil, triés par date croissante.
    pub fn thread(&self, thread_id: &str, limit: usize) -> Result<Vec<MessageSummary>> {
        let _ = (thread_id, limit);
        todo!("index::MailboxIndex::thread")
    }

    /// Compteurs de labels (facettes), triés par count décroissant puis nom.
    pub fn label_counts(&self) -> Result<Vec<LabelCount>> {
        todo!("index::MailboxIndex::label_counts")
    }

    pub fn stats(&self) -> Result<IndexStats> {
        todo!("index::MailboxIndex::stats")
    }

    /// Adresses d'expéditeur commençant par `prefix` (minuscules), les plus fréquentes d'abord.
    pub fn suggest_senders(&self, prefix: &str, limit: usize) -> Result<Vec<Suggestion>> {
        let _ = (prefix, limit);
        todo!("index::MailboxIndex::suggest_senders")
    }
}

/// Poignée d'écriture. `add` est `&self` pour permettre l'ajout depuis plusieurs threads (rayon).
pub struct IndexWriterHandle {
    _private: (),
}

impl IndexWriterHandle {
    pub fn add(&self, msg: &IndexedMessage) -> Result<()> {
        let _ = msg;
        todo!("index::IndexWriterHandle::add")
    }

    pub fn commit(&mut self) -> Result<()> {
        todo!("index::IndexWriterHandle::commit")
    }

    /// Commit final + attente de la fusion des segments.
    pub fn finish(self) -> Result<()> {
        todo!("index::IndexWriterHandle::finish")
    }
}
