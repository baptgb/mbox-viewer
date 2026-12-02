//! Gmail-style query language → AST.
//!
//! Full grammar and semantics: `docs/superpowers/specs/2026-12-01-mbox-viewer-design.md` §5.
//! The parser never returns an error: it produces the best possible `Query` plus readable
//! `warnings` (in English) for whatever was ignored or reinterpreted.

use serde::{Deserialize, Serialize};

mod display;
mod lexer;
mod parser;
mod values;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextField {
    /// Free text: subject, sender, recipients, body, attachment names.
    Any,
    From,
    To,
    Cc,
    Bcc,
    Subject,
    Body,
    Filename,
    Label,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Term {
    /// A word (already lowercase, not folded: the index tokenizer takes care of that).
    Word(String),
    /// Exact phrase between quotes (raw text, not tokenized).
    Phrase(String),
    /// Prefix (`rapp*`).
    Prefix(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Node {
    And(Vec<Node>),
    Or(Vec<Node>),
    Not(Box<Node>),
    Text {
        field: TextField,
        term: Term,
    },
    HasAttachment,
    /// Bounds in Unix seconds, UTC: `from` inclusive, `to` exclusive.
    DateRange {
        from: Option<i64>,
        to: Option<i64>,
    },
    /// Size in bytes: `larger_than` strict (>), `smaller_than` strict (<).
    SizeRange {
        larger_than: Option<u64>,
        smaller_than: Option<u64>,
    },
    /// `thread:<id>`: exact thread identifier.
    Thread(String),
    /// `tag:<name>`: tag name (annotation layer), raw value, not folded (trimmed).
    /// Resolved by the state layer into [`Node::IdSet`] before the search.
    Tag(String),
    /// `folder:<name>`: virtual folder name, raw value, not folded (trimmed).
    /// Resolved by the state layer into [`Node::IdSet`] before the search.
    Folder(String),
    /// Explicit set of message identifiers (`MessageSummary.id`); empty = no result. Never
    /// produced by the parser.
    IdSet(Vec<u64>),
    /// Empty query: everything.
    MatchAll,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub root: Node,
    /// Positive text terms (words/phrases/prefixes, all fields) for highlighting in the UI.
    pub highlight_terms: Vec<String>,
    pub warnings: Vec<String>,
}

/// Time zone in which `before:` / `after:` interpret midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateZone {
    /// Fixed offset in seconds (local time − UTC, e.g. +3600 for UTC+1).
    Fixed(i32),
    /// Machine time zone: the offset is the one **in effect on the requested date**
    /// (summer / winter time), not today's.
    Local,
}

/// Context for resolving relative and local dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseContext {
    /// Current instant (Unix seconds, UTC) for `older_than:` / `newer_than:`.
    pub now: i64,
    /// Time zone of the `before:` / `after:` bounds.
    pub zone: DateZone,
}

impl ParseContext {
    /// Context based on the machine clock and local time zone.
    pub fn local() -> Self {
        ParseContext {
            now: chrono::Utc::now().timestamp(),
            zone: DateZone::Local,
        }
    }
}

/// Annotation-layer operator designating a name (`tag:` or `folder:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationOperator {
    Tag,
    Folder,
}

/// Rewrites the `tag:<old>` / `folder:<old>` terms (according to `operator`; case and edge
/// spaces ignored, like name resolution) into `tag:"<new>"` / `folder:"<new>"`, following the
/// lexer rules (phrases, values of other operators, negation and parentheses preserved).
/// `None` if no term designates `old`. Keeps the stored folder queries valid when a tag or a
/// folder is renamed.
pub fn rename_annotation_term(
    query: &str,
    operator: AnnotationOperator,
    old: &str,
    new: &str,
) -> Option<String> {
    lexer::rename_annotation_term(query, operator, old, new)
}

/// Parses `input` with the local context (machine clock + time zone).
pub fn parse(input: &str) -> Query {
    parse_with(input, &ParseContext::local())
}

/// Maximum number of warnings returned (duplicates are merged).
const MAX_WARNINGS: usize = 20;

/// Deduplicated and bounded warnings.
#[derive(Debug, Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn push(&mut self, message: String) {
        if self.0.len() < MAX_WARNINGS && !self.0.contains(&message) {
            self.0.push(message);
        }
    }
}

/// Parses `input` with an explicit context (deterministic tests).
pub fn parse_with(input: &str, ctx: &ParseContext) -> Query {
    let mut warnings = Warnings::default();
    let tokens = lexer::tokenize(input, &mut warnings);
    let root = parser::parse_tokens(tokens, ctx, &mut warnings);
    let highlight_terms = parser::highlight_terms(&root);
    Query {
        root,
        highlight_terms,
        warnings: warnings.0,
    }
}
