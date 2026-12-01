//! Langage de requête façon Gmail → AST.
//!
//! Grammaire et sémantique complètes : `docs/superpowers/specs/2026-12-01-mbox-viewer-design.md` §5.
//! Le parseur ne retourne jamais d'erreur : il produit la meilleure `Query` possible et des
//! `warnings` lisibles (en français) pour ce qui a été ignoré ou réinterprété.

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
    /// Texte libre : sujet, expéditeur, destinataires, corps, noms de pièces jointes.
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
    /// Un mot (déjà en minuscules, non plié : le tokenizer de l'index s'en charge).
    Word(String),
    /// Phrase exacte entre guillemets (texte brut, non tokenisé).
    Phrase(String),
    /// Préfixe (`rapp*`).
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
    /// Bornes en secondes Unix UTC : `from` inclusif, `to` exclusif.
    DateRange {
        from: Option<i64>,
        to: Option<i64>,
    },
    /// Taille en octets : `larger_than` strict (>), `smaller_than` strict (<).
    SizeRange {
        larger_than: Option<u64>,
        smaller_than: Option<u64>,
    },
    /// `thread:<id>` — identifiant de fil exact.
    Thread(String),
    /// `tag:<nom>` — nom de tag (couche d'annotations), valeur brute non pliée (trim).
    /// Résolu par la couche état en [`Node::IdSet`] avant la recherche.
    Tag(String),
    /// `folder:<nom>` — nom de dossier virtuel, valeur brute non pliée (trim).
    /// Résolu par la couche état en [`Node::IdSet`] avant la recherche.
    Folder(String),
    /// Ensemble explicite d'identifiants de messages (`MessageSummary.id`) ; vide = aucun
    /// résultat. Jamais produit par le parseur.
    IdSet(Vec<u64>),
    /// Requête vide : tout.
    MatchAll,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub root: Node,
    /// Termes positifs de texte (mots/phrases/préfixes, tous champs) pour le surlignage côté UI.
    pub highlight_terms: Vec<String>,
    pub warnings: Vec<String>,
}

/// Fuseau dans lequel `before:` / `after:` interprètent minuit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateZone {
    /// Décalage fixe en secondes (heure locale − UTC, ex. +3600 pour UTC+1).
    Fixed(i32),
    /// Fuseau de la machine : le décalage est celui **en vigueur à la date demandée**
    /// (heure d'été / d'hiver), pas celui d'aujourd'hui.
    Local,
}

/// Contexte de résolution des dates relatives et locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseContext {
    /// Instant courant (secondes Unix UTC) pour `older_than:` / `newer_than:`.
    pub now: i64,
    /// Fuseau des bornes de `before:` / `after:`.
    pub zone: DateZone,
}

impl ParseContext {
    /// Contexte basé sur l'horloge et le fuseau local de la machine.
    pub fn local() -> Self {
        ParseContext {
            now: chrono::Utc::now().timestamp(),
            zone: DateZone::Local,
        }
    }
}

/// Opérateur de la couche d'annotations désignant un nom (`tag:` ou `folder:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationOperator {
    Tag,
    Folder,
}

/// Réécrit les termes `tag:<old>` / `folder:<old>` (selon `operator` ; casse et espaces de bord
/// ignorés, comme la résolution des noms) en `tag:"<new>"` / `folder:"<new>"`, en suivant les
/// règles du lexer (phrases, valeurs d'autres opérateurs, négation et parenthèses conservées).
/// `None` si aucun terme ne désigne `old`. Sert à garder valides les requêtes mémorisées des
/// dossiers quand un tag ou un dossier est renommé.
pub fn rename_annotation_term(
    query: &str,
    operator: AnnotationOperator,
    old: &str,
    new: &str,
) -> Option<String> {
    lexer::rename_annotation_term(query, operator, old, new)
}

/// Analyse `input` avec le contexte local (horloge + fuseau de la machine).
pub fn parse(input: &str) -> Query {
    parse_with(input, &ParseContext::local())
}

/// Nombre maximal d'avertissements retournés (les doublons sont fusionnés).
const MAX_WARNINGS: usize = 20;

/// Avertissements dédoublonnés et bornés.
#[derive(Debug, Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn push(&mut self, message: String) {
        if self.0.len() < MAX_WARNINGS && !self.0.contains(&message) {
            self.0.push(message);
        }
    }
}

/// Analyse `input` avec un contexte explicite (tests déterministes).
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
