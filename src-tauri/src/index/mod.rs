//! Index plein texte tantivy d'une mailbox : schéma, écriture, recherche, facettes.
//!
//! Schéma et tokenizers : spec §4. Traduction AST → requête tantivy : spec §3.2.
//! Les méthodes publiques ci-dessous constituent le contrat utilisé par `indexer`, `state`
//! et `commands`. La structure interne de `MailboxIndex` / `IndexWriterHandle` est libre.

mod document;
pub mod indexer;
mod keys;
pub mod schema;
mod search;
mod tokenizers;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tantivy::collector::sort_key::{SortBySimilarityScore, SortByStaticFastValue};
use tantivy::collector::{Count, FacetCollector, TopDocs};
use tantivy::query::{AllQuery, BooleanQuery, Occur, Query as TQuery, TermQuery, TermSetQuery};
use tantivy::schema::{Facet, IndexRecordOption};
use tantivy::snippet::SnippetGenerator;
use tantivy::{
    DocAddress, Index, IndexReader, IndexWriter, Order, ReloadPolicy, Searcher, TantivyDocument,
};

use crate::error::{AppError, Result};
use crate::mbox::{Address, ParsedMessage};
use crate::query::Query;

use self::document::{build_document, location_of, normalize_ws, stored_body, summary_of};
use self::keys::KeyCollector;
use self::schema::{F_DATE, F_ID, F_LABEL_FACET, Fields, build_schema};
use self::search::{Translator, normalize_id};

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
        SearchOptions {
            offset: 0,
            limit: 50,
            sort: SortOrder::DateDesc,
            with_snippets: true,
        }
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
    /// Tags appliqués (couche d'annotations) ; rempli par la couche état, vide côté index.
    #[serde(default)]
    pub tag_ids: Vec<String>,
    /// Dossiers virtuels contenant le message ; rempli par la couche état, vide côté index.
    #[serde(default)]
    pub folder_ids: Vec<String>,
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

/// Résultat de [`MailboxIndex::keys_matching`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchingKeys {
    /// `(id, clé d'annotation)` de tous les messages correspondants, triés par `id`.
    Found(Vec<(u64, String)>),
    /// Nombre de correspondances, supérieur au plafond demandé : rien n'est collecté.
    TooMany(u64),
}

/// Message prêt à être indexé.
#[derive(Debug, Clone)]
pub struct IndexedMessage {
    pub id: u64,
    pub offset: u64,
    pub length: u64,
    pub parsed: ParsedMessage,
}

/// `limit` maximal d'une page de recherche.
pub const MAX_SEARCH_LIMIT: usize = 200;
/// Nombre maximal de messages retournés par `thread`.
const MAX_THREAD_LIMIT: usize = 10_000;
/// Longueur maximale (caractères) d'un extrait.
const SNIPPET_MAX_CHARS: usize = 160;
/// Bornes du budget mémoire du writer (tantivy impose ≥ 15 Mo par thread).
const MIN_WRITER_HEAP: usize = 15_000_000;
const MAX_WRITER_HEAP: usize = 2_000_000_000;

/// Identifiant de fil : `X-GM-THRID`, sinon première entrée de `References`, sinon
/// `In-Reply-To`, sinon `Message-ID`, sinon `"msg-<fallback_id>"`. Normalisé (sans `<>`, trim).
pub fn compute_thread_id(parsed: &ParsedMessage, fallback_id: u64) -> String {
    let candidates = parsed
        .gmail_thread_id
        .iter()
        .chain(parsed.references.first())
        .chain(parsed.in_reply_to.iter())
        .chain(parsed.message_id.iter());
    for candidate in candidates {
        let normalized = normalize_id(candidate);
        if !normalized.is_empty() {
            return normalized;
        }
    }
    format!("msg-{fallback_id}")
}

/// Avertissements du parseur suivis de ceux de la traduction, sans doublon.
fn merge_warnings(parser: &[String], translator: &[String]) -> Vec<String> {
    let mut out = parser.to_vec();
    for w in translator {
        if !out.contains(w) {
            out.push(w.clone());
        }
    }
    out
}

/// Index tantivy d'une mailbox (ouvert en lecture ; `writer()` pour écrire).
pub struct MailboxIndex {
    index: Index,
    reader: IndexReader,
    fields: Fields,
}

impl MailboxIndex {
    /// Crée un index vide dans `dir` (le vide s'il existe).
    pub fn create(dir: &Path) -> Result<Self> {
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        std::fs::create_dir_all(dir)?;
        let index = Index::create_in_dir(dir, build_schema())?;
        Self::from_index(index)
    }

    /// Ouvre un index existant.
    pub fn open(dir: &Path) -> Result<Self> {
        if !dir.is_dir() {
            return Err(AppError::Index(format!(
                "index introuvable : {}",
                dir.display()
            )));
        }
        let index = Index::open_in_dir(dir)?;
        Self::from_index(index)
    }

    fn from_index(index: Index) -> Result<Self> {
        // Les tokenizers custom ne sont pas persistés : à enregistrer à chaque ouverture.
        tokenizers::register_all(index.tokenizers());
        let fields = Fields::from_schema(&index.schema())?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(MailboxIndex {
            index,
            reader,
            fields,
        })
    }

    /// Obtient un writer (un seul à la fois par index).
    pub fn writer(&self, heap_bytes: usize) -> Result<IndexWriterHandle> {
        let heap = heap_bytes.clamp(MIN_WRITER_HEAP, MAX_WRITER_HEAP);
        let writer: IndexWriter<TantivyDocument> = self.index.writer(heap)?;
        Ok(IndexWriterHandle {
            writer,
            fields: self.fields,
            reader: self.reader.clone(),
        })
    }

    /// Recharge le reader après un commit externe.
    pub fn reload(&self) -> Result<()> {
        self.reader.reload()?;
        Ok(())
    }

    pub fn search(&self, query: &Query, opts: &SearchOptions) -> Result<SearchResponse> {
        let started = Instant::now();
        let searcher = self.reader.searcher();
        let mut translator = Translator::new(&searcher, &self.fields);
        let tquery = translator.translate(&query.root)?;

        let limit = opts.limit.min(MAX_SEARCH_LIMIT);
        let num_docs = usize::try_from(searcher.num_docs()).unwrap_or(usize::MAX);
        let offset = opts.offset.min(num_docs);
        let (total, addresses) = if limit == 0 {
            (searcher.search(&*tquery, &Count)?, Vec::new())
        } else {
            let range = offset..offset.saturating_add(limit);
            self.top_docs(&searcher, &*tquery, range, opts.sort)?
        };

        let generator = match translator.snippet_query() {
            Some(q) if opts.with_snippets => {
                let mut generator = SnippetGenerator::create(&searcher, &*q, self.fields.body)?;
                generator.set_max_num_chars(SNIPPET_MAX_CHARS);
                Some(generator)
            }
            _ => None,
        };

        let mut items = Vec::with_capacity(addresses.len());
        for address in addresses {
            let doc: TantivyDocument = searcher.doc(address)?;
            let mut summary = summary_of(&self.fields, &doc);
            if let Some(generator) = &generator {
                let body = normalize_ws(&stored_body(&self.fields, &doc));
                let snippet = generator.snippet(&body);
                if !snippet.is_empty() {
                    summary.snippet = Some(snippet.to_html());
                }
            }
            items.push(summary);
        }

        Ok(SearchResponse {
            total: total as u64,
            items,
            highlight_terms: query.highlight_terms.clone(),
            warnings: merge_warnings(&query.warnings, translator.warnings()),
            took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }

    /// Compte total + adresses de la page demandée, selon l'ordre de tri.
    ///
    /// Pagination profonde (SRCH-8) : `TopDocs::for_doc_range` collecte les `offset + limit`
    /// meilleurs documents puis saute les `offset` premiers ; tantivy 0.27 garde pour cela un
    /// tampon d'au plus 2 × (`offset + limit`) entrées par segment, élagué par seuil. Le temps
    /// reste linéaire en nombre de correspondances et la mémoire en O(`offset`) (quelques
    /// dizaines d'octets par entrée et par segment), `offset` étant borné par
    /// [`MailboxIndex::search`] au nombre de documents : le pire cas n'est atteint qu'en
    /// faisant défiler la liste jusqu'au bout. Pas de pagination par curseur
    /// (`search_after`) : inutile au défilement infini de l'UI.
    fn top_docs(
        &self,
        searcher: &Searcher,
        query: &dyn TQuery,
        range: std::ops::Range<usize>,
        sort: SortOrder,
    ) -> Result<(usize, Vec<DocAddress>)> {
        fn strip<K>(docs: Vec<(K, DocAddress)>) -> Vec<DocAddress> {
            docs.into_iter().map(|(_, a)| a).collect()
        }
        let by_date = |order: Order| {
            (
                (SortByStaticFastValue::<i64>::for_field(F_DATE), order),
                (SortByStaticFastValue::<u64>::for_field(F_ID), order),
            )
        };
        Ok(match sort {
            SortOrder::DateDesc => {
                let collector = TopDocs::for_doc_range(range).order_by(by_date(Order::Desc));
                let (n, docs) = searcher.search(query, &(Count, collector))?;
                (n, strip(docs))
            }
            SortOrder::DateAsc => {
                let collector = TopDocs::for_doc_range(range).order_by(by_date(Order::Asc));
                let (n, docs) = searcher.search(query, &(Count, collector))?;
                (n, strip(docs))
            }
            SortOrder::Relevance => {
                let collector = TopDocs::for_doc_range(range).order_by((
                    (SortBySimilarityScore, Order::Desc),
                    (SortByStaticFastValue::<i64>::for_field(F_DATE), Order::Desc),
                ));
                let (n, docs) = searcher.search(query, &(Count, collector))?;
                (n, strip(docs))
            }
        })
    }

    /// `(id, clé d'annotation)` des documents correspondant à `query`, triés par `id`.
    fn collect_keys(&self, searcher: &Searcher, query: &dyn TQuery) -> Result<Vec<(u64, String)>> {
        let mut pairs = searcher.search(query, &KeyCollector)?;
        pairs.sort_unstable();
        pairs.dedup();
        Ok(pairs)
    }

    /// Clés d'annotation (`annotations::message_key`) des messages `ids` existants, triées par
    /// `id` ; les ids inconnus sont ignorés.
    pub fn keys_for_ids(&self, ids: &[u64]) -> Result<Vec<(u64, String)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let searcher = self.reader.searcher();
        let field = self.fields.id;
        let query = TermSetQuery::new(ids.iter().map(|id| tantivy::Term::from_field_u64(field, *id)));
        self.collect_keys(&searcher, &query)
    }

    /// Messages portant l'une des clés d'annotation `keys` : `(id, clé)` triés par `id`. Une clé
    /// peut désigner plusieurs messages (Message-ID dupliqué) ; une clé introuvable est absente.
    pub fn ids_for_keys(&self, keys: &[String]) -> Result<Vec<(u64, String)>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let searcher = self.reader.searcher();
        let field = self.fields.message_key;
        let query =
            TermSetQuery::new(keys.iter().map(|key| tantivy::Term::from_field_text(field, key)));
        self.collect_keys(&searcher, &query)
    }

    /// Tous les messages correspondant à `query` (sans pagination), avec leur clé
    /// d'annotation, ou [`MatchingKeys::TooMany`] s'il y en a plus de `cap`.
    pub fn keys_matching(&self, query: &Query, cap: usize) -> Result<MatchingKeys> {
        let searcher = self.reader.searcher();
        let mut translator = Translator::new(&searcher, &self.fields);
        let tquery = translator.translate(&query.root)?;
        let total = searcher.search(&*tquery, &Count)?;
        if total > cap {
            return Ok(MatchingKeys::TooMany(total as u64));
        }
        Ok(MatchingKeys::Found(self.collect_keys(&searcher, &*tquery)?))
    }

    /// Document stocké du message `id`, s'il existe.
    fn doc_by_id(&self, id: u64) -> Result<Option<TantivyDocument>> {
        let searcher = self.reader.searcher();
        let query = TermQuery::new(
            tantivy::Term::from_field_u64(self.fields.id, id),
            IndexRecordOption::Basic,
        );
        let hits = searcher.search(&query, &TopDocs::with_limit(1).order_by_score())?;
        match hits.first() {
            Some((_, address)) => Ok(Some(searcher.doc(*address)?)),
            None => Ok(None),
        }
    }

    pub fn summary(&self, id: u64) -> Result<Option<MessageSummary>> {
        Ok(self
            .doc_by_id(id)?
            .map(|doc| summary_of(&self.fields, &doc)))
    }

    /// `(offset, length)` du message dans le fichier mbox.
    pub fn location(&self, id: u64) -> Result<Option<(u64, u64)>> {
        Ok(self
            .doc_by_id(id)?
            .and_then(|doc| location_of(&self.fields, &doc)))
    }

    /// Messages d'un fil, triés par date croissante.
    pub fn thread(&self, thread_id: &str, limit: usize) -> Result<Vec<MessageSummary>> {
        let limit = limit.min(MAX_THREAD_LIMIT);
        if limit == 0 {
            return Ok(Vec::new());
        }
        let searcher = self.reader.searcher();
        let query = TermQuery::new(
            tantivy::Term::from_field_text(self.fields.thread_id, &normalize_id(thread_id)),
            IndexRecordOption::Basic,
        );
        let collector = TopDocs::with_limit(limit).order_by((
            (SortByStaticFastValue::<i64>::for_field(F_DATE), Order::Asc),
            (SortByStaticFastValue::<u64>::for_field(F_ID), Order::Asc),
        ));
        let hits = searcher.search(&query, &collector)?;
        let mut out = Vec::with_capacity(hits.len());
        for (_, address) in hits {
            let doc: TantivyDocument = searcher.doc(address)?;
            out.push(summary_of(&self.fields, &doc));
        }
        Ok(out)
    }

    /// Compteurs de labels (facettes), triés par count décroissant puis nom.
    pub fn label_counts(&self) -> Result<Vec<LabelCount>> {
        let searcher = self.reader.searcher();
        let mut collector = FacetCollector::for_field(F_LABEL_FACET);
        collector.add_facet(Facet::from_path(["label"]));
        let counts = searcher.search(&AllQuery, &collector)?;
        let mut out: Vec<LabelCount> = counts
            .get(Facet::from_path(["label"]))
            .filter_map(|(facet, count)| {
                facet.to_path().last().map(|label| LabelCount {
                    label: (*label).to_string(),
                    count,
                })
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
        Ok(out)
    }

    pub fn stats(&self) -> Result<IndexStats> {
        let searcher = self.reader.searcher();
        let known_dates = BooleanQuery::new(vec![
            (Occur::Must, Box::new(AllQuery) as Box<dyn TQuery>),
            (
                Occur::MustNot,
                Box::new(TermQuery::new(
                    tantivy::Term::from_field_i64(self.fields.date, 0),
                    IndexRecordOption::Basic,
                )),
            ),
        ]);
        let extreme = |order: Order| -> Result<Option<i64>> {
            let collector = TopDocs::with_limit(1).order_by_fast_field::<i64>(F_DATE, order);
            let hits = searcher.search(&known_dates, &collector)?;
            Ok(hits.first().and_then(|(value, _)| *value))
        };
        Ok(IndexStats {
            num_docs: searcher.num_docs(),
            date_min: extreme(Order::Asc)?,
            date_max: extreme(Order::Desc)?,
        })
    }

    /// Adresses d'expéditeur commençant par `prefix` (minuscules), les plus fréquentes d'abord.
    pub fn suggest_senders(&self, prefix: &str, limit: usize) -> Result<Vec<Suggestion>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let prefix = prefix.trim().to_lowercase();
        let prefix_bytes = prefix.as_bytes();
        let searcher = self.reader.searcher();
        let mut counts: HashMap<String, u64> = HashMap::new();
        for segment in searcher.segment_readers() {
            let inverted = segment.inverted_index(self.fields.from_addr)?;
            let mut stream = inverted.terms().range().ge(prefix_bytes).into_stream()?;
            while stream.advance() {
                let key = stream.key();
                if !key.starts_with(prefix_bytes) {
                    break;
                }
                if let Ok(value) = std::str::from_utf8(key) {
                    *counts.entry(value.to_string()).or_insert(0) +=
                        u64::from(stream.value().doc_freq);
                }
            }
        }
        let mut out: Vec<Suggestion> = counts
            .into_iter()
            .map(|(value, count)| Suggestion { value, count })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        out.truncate(limit);
        Ok(out)
    }
}

/// Poignée d'écriture. `add` est `&self` pour permettre l'ajout depuis plusieurs threads (rayon).
pub struct IndexWriterHandle {
    writer: IndexWriter<TantivyDocument>,
    fields: Fields,
    /// Reader de la `MailboxIndex` d'origine, rechargé après chaque commit.
    reader: IndexReader,
}

impl IndexWriterHandle {
    pub fn add(&self, msg: &IndexedMessage) -> Result<()> {
        self.writer
            .add_document(build_document(&self.fields, msg))?;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<()> {
        self.writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    /// Commit final + attente de la fusion des segments. En cas d'échec du commit, l'écriture
    /// est abandonnée comme par [`IndexWriterHandle::abort`] (fichiers relâchés).
    pub fn finish(mut self) -> Result<()> {
        if let Err(e) = self.writer.commit() {
            if let Err(abort) = self.abort() {
                log::warn!("abandon de l'écriture après un commit en échec : {abort}");
            }
            return Err(e.into());
        }
        self.writer.wait_merging_threads()?;
        self.reader.reload()?;
        Ok(())
    }

    /// Abandon (annulation, erreur) : annule les documents non commités puis **attend la fin
    /// des fusions de segments**, qui sinon continuent après la destruction du writer en
    /// gardant des fichiers ouverts/mappés. À appeler avant de supprimer le dossier d'index
    /// (sous Windows, un fichier mappé ne peut pas être supprimé).
    pub fn abort(mut self) -> Result<()> {
        let rolled_back = self.writer.rollback();
        let merged = self.writer.wait_merging_threads();
        rolled_back?;
        merged?;
        Ok(())
    }
}
