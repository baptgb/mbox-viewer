//! Traduction récursive de l'AST de requête (`crate::query::Node`) en requête tantivy.
//!
//! Convention : une traduction `None` est « neutre » (aucune contrainte — ex. requête vide ou
//! mot ne produisant aucun token). `And` l'ignore, `Or` devient neutre, la racine devient
//! `AllQuery`.

use std::collections::BTreeSet;
use std::ops::Bound;

use tantivy::Searcher;
use tantivy::query::{
    AllQuery, BooleanQuery, BoostQuery, EmptyQuery, Occur, PhrasePrefixQuery, PhraseQuery,
    Query as TQuery, RangeQuery, TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption};
use tantivy::tokenizer::TextAnalyzer;

use super::schema::Fields;
use super::tokenizers::{fold, label_analyzer, split_chunks, text_analyzer, tokens_of};
use crate::error::Result;
use crate::query::{Node, Term as QTerm, TextField};

/// Nombre maximal de termes produits par l'expansion d'un préfixe.
pub const MAX_PREFIX_EXPANSIONS: usize = 200;

type BoxQuery = Box<dyn TQuery>;

/// Famille d'analyse d'un champ texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Texte libre (`subject`, `body`) : tokenizer `text`.
    Text,
    /// Champs composés (adresses, noms de fichiers) : morceaux + sous-parties.
    Compound,
    /// Labels : un label = un token.
    Label,
}

/// Normalise un identifiant de message / fil : trim, contenu entre `<…>`, minuscules.
pub fn normalize_id(raw: &str) -> String {
    let s = raw.trim();
    let inner = match s.find('<') {
        Some(open) => {
            let rest = &s[open + 1..];
            match rest.find('>') {
                Some(close) => &rest[..close],
                None => rest,
            }
        }
        None => s,
    };
    inner
        .trim_matches(|c: char| c == '<' || c == '>' || c.is_whitespace())
        .to_lowercase()
}

fn term_query(field: Field, text: &str) -> BoxQuery {
    Box::new(TermQuery::new(
        tantivy::Term::from_field_text(field, text),
        IndexRecordOption::WithFreqs,
    ))
}

/// 0 token → neutre ; 1 → `TermQuery` ; plusieurs → `PhraseQuery`.
fn tokens_query(field: Field, tokens: &[String]) -> Option<BoxQuery> {
    match tokens {
        [] => None,
        [one] => Some(term_query(field, one)),
        many => Some(Box::new(PhraseQuery::new(
            many.iter()
                .map(|t| tantivy::Term::from_field_text(field, t))
                .collect(),
        ))),
    }
}

fn should(mut clauses: Vec<BoxQuery>) -> Option<BoxQuery> {
    match clauses.len() {
        0 => None,
        1 => clauses.pop(),
        _ => Some(Box::new(BooleanQuery::new(
            clauses.into_iter().map(|q| (Occur::Should, q)).collect(),
        ))),
    }
}

fn must(mut clauses: Vec<BoxQuery>) -> Option<BoxQuery> {
    match clauses.len() {
        0 => None,
        1 => clauses.pop(),
        _ => Some(Box::new(BooleanQuery::new(
            clauses.into_iter().map(|q| (Occur::Must, q)).collect(),
        ))),
    }
}

/// `AllQuery` privé de `excluded`.
fn all_but(excluded: BoxQuery) -> BoxQuery {
    Box::new(BooleanQuery::new(vec![
        (Occur::Must, Box::new(AllQuery) as BoxQuery),
        (Occur::MustNot, excluded),
    ]))
}

pub struct Translator<'a> {
    searcher: &'a Searcher,
    fields: &'a Fields,
    text: TextAnalyzer,
    label: TextAnalyzer,
    /// Requêtes positives (hors négation) sur `body`, pour les extraits.
    body_queries: Vec<BoxQuery>,
}

impl<'a> Translator<'a> {
    pub fn new(searcher: &'a Searcher, fields: &'a Fields) -> Self {
        Translator {
            searcher,
            fields,
            text: text_analyzer(),
            label: label_analyzer(),
            body_queries: Vec::new(),
        }
    }

    /// Traduit la racine ; `AllQuery` si la requête est neutre.
    pub fn translate(&mut self, root: &Node) -> Result<BoxQuery> {
        Ok(self
            .node(root, false)?
            .unwrap_or_else(|| Box::new(AllQuery)))
    }

    /// Requête servant aux extraits (union des requêtes positives sur `body`), si au moins une.
    pub fn snippet_query(&self) -> Option<BoxQuery> {
        if self.body_queries.is_empty() {
            return None;
        }
        Some(Box::new(BooleanQuery::union(
            self.body_queries.iter().map(|q| q.box_clone()).collect(),
        )))
    }

    fn node(&mut self, node: &Node, negated: bool) -> Result<Option<BoxQuery>> {
        Ok(match node {
            Node::MatchAll => None,
            Node::And(children) => self.and(children, negated)?,
            Node::Or(children) => {
                let mut clauses = Vec::with_capacity(children.len());
                let mut neutral = false;
                for child in children {
                    match self.node(child, negated)? {
                        Some(q) => clauses.push(q),
                        None => neutral = true,
                    }
                }
                if neutral { None } else { should(clauses) }
            }
            Node::Not(inner) => self.node(inner, !negated)?.map(all_but),
            Node::Text { field, term } => self.text(*field, term, negated)?,
            Node::HasAttachment => Some(Box::new(TermQuery::new(
                tantivy::Term::from_field_u64(self.fields.has_attachment, 1),
                IndexRecordOption::Basic,
            ))),
            Node::DateRange { from, to } => self.date_range(*from, *to),
            Node::SizeRange {
                larger_than,
                smaller_than,
            } => self.size_range(*larger_than, *smaller_than),
            Node::Thread(id) => Some(Box::new(TermQuery::new(
                tantivy::Term::from_field_text(self.fields.thread_id, &normalize_id(id)),
                IndexRecordOption::Basic,
            ))),
        })
    }

    fn and(&mut self, children: &[Node], negated: bool) -> Result<Option<BoxQuery>> {
        let mut clauses: Vec<(Occur, BoxQuery)> = Vec::with_capacity(children.len() + 1);
        let mut positive = 0usize;
        for child in children {
            match child {
                Node::Not(inner) => {
                    if let Some(q) = self.node(inner, !negated)? {
                        clauses.push((Occur::MustNot, q));
                    }
                }
                other => {
                    if let Some(q) = self.node(other, negated)? {
                        clauses.push((Occur::Must, q));
                        positive += 1;
                    }
                }
            }
        }
        if clauses.is_empty() {
            return Ok(None);
        }
        if positive == 0 {
            clauses.push((Occur::Must, Box::new(AllQuery)));
        } else if clauses.len() == 1 {
            return Ok(clauses.pop().map(|(_, q)| q));
        }
        Ok(Some(Box::new(BooleanQuery::new(clauses))))
    }

    fn targets(&self, field: TextField) -> Vec<(Field, Kind, f32)> {
        let f = self.fields;
        match field {
            TextField::Any => vec![
                (f.subject, Kind::Text, 3.0),
                (f.from, Kind::Compound, 2.0),
                (f.to, Kind::Compound, 1.0),
                (f.cc, Kind::Compound, 1.0),
                (f.body, Kind::Text, 1.0),
                (f.attachment_names, Kind::Compound, 1.0),
            ],
            TextField::From => vec![(f.from, Kind::Compound, 1.0)],
            TextField::To => vec![(f.to, Kind::Compound, 1.0)],
            TextField::Cc => vec![(f.cc, Kind::Compound, 1.0)],
            TextField::Bcc => vec![(f.bcc, Kind::Compound, 1.0)],
            TextField::Subject => vec![(f.subject, Kind::Text, 1.0)],
            TextField::Body => vec![(f.body, Kind::Text, 1.0)],
            TextField::Filename => vec![(f.attachment_names, Kind::Compound, 1.0)],
            TextField::Label => vec![(f.labels, Kind::Label, 1.0)],
        }
    }

    fn text(&mut self, field: TextField, term: &QTerm, negated: bool) -> Result<Option<BoxQuery>> {
        let mut clauses = Vec::new();
        for (target, kind, boost) in self.targets(field) {
            let Some(q) = self.field_query(target, kind, term)? else {
                continue;
            };
            if target == self.fields.body && !negated {
                self.body_queries.push(q.box_clone());
            }
            let q: BoxQuery = if (boost - 1.0).abs() > f32::EPSILON {
                Box::new(BoostQuery::new(q, boost))
            } else {
                q
            };
            clauses.push(q);
        }
        Ok(should(clauses))
    }

    fn field_query(&mut self, field: Field, kind: Kind, term: &QTerm) -> Result<Option<BoxQuery>> {
        match kind {
            Kind::Text => self.text_field_query(field, term),
            Kind::Compound => self.compound_field_query(field, term),
            Kind::Label => self.label_field_query(field, term),
        }
    }

    fn text_field_query(&mut self, field: Field, term: &QTerm) -> Result<Option<BoxQuery>> {
        match term {
            QTerm::Word(w) | QTerm::Phrase(w) => {
                Ok(tokens_query(field, &tokens_of(&mut self.text, w)))
            }
            QTerm::Prefix(p) => {
                let tokens = tokens_of(&mut self.text, p);
                match tokens.as_slice() {
                    [] => Ok(None),
                    [one] => self.expand_prefix(field, one).map(Some),
                    many => Ok(Some(phrase_prefix(field, many))),
                }
            }
        }
    }

    fn compound_field_query(&mut self, field: Field, term: &QTerm) -> Result<Option<BoxQuery>> {
        let (text, is_prefix, is_phrase) = match term {
            QTerm::Word(w) => (w.as_str(), false, false),
            QTerm::Phrase(p) => (p.as_str(), false, true),
            QTerm::Prefix(p) => (p.as_str(), true, false),
        };
        let chunks: Vec<(String, Vec<String>)> = split_chunks(text)
            .into_iter()
            .map(|c| {
                let full = fold(&text[c.range.clone()]);
                let parts = c.parts.iter().map(|r| fold(&text[r.clone()])).collect();
                (full, parts)
            })
            .collect();
        if is_phrase {
            let flat: Vec<String> = chunks.into_iter().flat_map(|(_, parts)| parts).collect();
            return Ok(tokens_query(field, &flat));
        }
        let last = chunks.len().saturating_sub(1);
        let mut clauses = Vec::with_capacity(chunks.len());
        for (i, (full, parts)) in chunks.iter().enumerate() {
            if is_prefix && i == last {
                let mut alternatives = vec![self.expand_prefix(field, full)?];
                if parts.len() > 1 {
                    alternatives.push(phrase_prefix(field, parts));
                }
                clauses.extend(should(alternatives));
            } else if parts.len() == 1 {
                clauses.push(term_query(field, &parts[0]));
            } else {
                let mut alternatives = vec![term_query(field, full)];
                alternatives.extend(tokens_query(field, parts));
                clauses.extend(should(alternatives));
            }
        }
        Ok(must(clauses))
    }

    fn label_field_query(&mut self, field: Field, term: &QTerm) -> Result<Option<BoxQuery>> {
        match term {
            QTerm::Word(w) | QTerm::Phrase(w) => {
                let mut clauses = Vec::new();
                for token in tokens_of(&mut self.label, w) {
                    // Syntaxe Gmail : `label:reseaux-sociaux` désigne « Réseaux sociaux ».
                    let mut alternatives = vec![term_query(field, &token)];
                    if token.contains('-') {
                        alternatives.push(term_query(field, &token.replace('-', " ")));
                    }
                    clauses.extend(should(alternatives));
                }
                Ok(must(clauses))
            }
            QTerm::Prefix(p) => {
                let folded = fold(p.trim());
                if folded.is_empty() {
                    return Ok(None);
                }
                self.expand_prefix(field, &folded).map(Some)
            }
        }
    }

    /// Expansion d'un préfixe via les dictionnaires de termes (au plus
    /// `MAX_PREFIX_EXPANSIONS` termes) → union de `TermQuery` (surlignables dans les extraits).
    fn expand_prefix(&self, field: Field, prefix: &str) -> Result<BoxQuery> {
        let mut found: BTreeSet<String> = BTreeSet::new();
        let prefix_bytes = prefix.as_bytes();
        'segments: for segment in self.searcher.segment_readers() {
            let inverted = segment.inverted_index(field)?;
            let mut stream = inverted.terms().range().ge(prefix_bytes).into_stream()?;
            while stream.advance() {
                let key = stream.key();
                if !key.starts_with(prefix_bytes) {
                    break;
                }
                if let Ok(s) = std::str::from_utf8(key) {
                    found.insert(s.to_string());
                    if found.len() >= MAX_PREFIX_EXPANSIONS {
                        break 'segments;
                    }
                }
            }
        }
        let clauses: Vec<BoxQuery> = found.iter().map(|t| term_query(field, t)).collect();
        Ok(should(clauses).unwrap_or_else(|| Box::new(EmptyQuery)))
    }

    fn date_range(&self, from: Option<i64>, to: Option<i64>) -> Option<BoxQuery> {
        let f = self.fields.date;
        if from.is_none() && to.is_none() {
            return None;
        }
        if let (Some(a), Some(b)) = (from, to)
            && a >= b
        {
            return Some(Box::new(EmptyQuery));
        }
        let lower = from.map_or(Bound::Unbounded, |v| {
            Bound::Included(tantivy::Term::from_field_i64(f, v))
        });
        let upper = to.map_or(Bound::Unbounded, |v| {
            Bound::Excluded(tantivy::Term::from_field_i64(f, v))
        });
        let range: BoxQuery = Box::new(RangeQuery::new(lower, upper));
        // Les dates inconnues sont indexées à 0 : elles ne doivent pas répondre à before:/after:.
        let includes_zero = from.is_none_or(|a| a <= 0) && to.is_none_or(|b| b > 0);
        if includes_zero {
            let zero: BoxQuery = Box::new(TermQuery::new(
                tantivy::Term::from_field_i64(f, 0),
                IndexRecordOption::Basic,
            ));
            Some(Box::new(BooleanQuery::new(vec![
                (Occur::Must, range),
                (Occur::MustNot, zero),
            ])))
        } else {
            Some(range)
        }
    }

    fn size_range(&self, larger: Option<u64>, smaller: Option<u64>) -> Option<BoxQuery> {
        let f = self.fields.size;
        if larger.is_none() && smaller.is_none() {
            return None;
        }
        if let (Some(l), Some(s)) = (larger, smaller)
            && l.saturating_add(1) >= s
        {
            return Some(Box::new(EmptyQuery));
        }
        let lower = larger.map_or(Bound::Unbounded, |v| {
            Bound::Excluded(tantivy::Term::from_field_u64(f, v))
        });
        let upper = smaller.map_or(Bound::Unbounded, |v| {
            Bound::Excluded(tantivy::Term::from_field_u64(f, v))
        });
        Some(Box::new(RangeQuery::new(lower, upper)))
    }
}

/// `PhrasePrefixQuery` (≥ 1 terme) dont le dernier terme est un préfixe.
fn phrase_prefix(field: Field, tokens: &[String]) -> BoxQuery {
    let mut q = PhrasePrefixQuery::new(
        tokens
            .iter()
            .map(|t| tantivy::Term::from_field_text(field, t))
            .collect(),
    );
    q.set_max_expansions(MAX_PREFIX_EXPANSIONS as u32);
    Box::new(q)
}

#[cfg(test)]
mod tests {
    use super::normalize_id;

    #[test]
    fn normalize_id_strips_brackets_and_lowercases() {
        assert_eq!(normalize_id("  <ABC@Example.COM> "), "abc@example.com");
        assert_eq!(normalize_id("abc@x"), "abc@x");
        assert_eq!(normalize_id("<a@b> (commentaire)"), "a@b");
        assert_eq!(normalize_id("<>"), "");
        assert_eq!(normalize_id("<abc"), "abc");
    }
}
