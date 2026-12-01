//! Analyse syntaxique : jetons → AST `Node`.
//!
//! Grammaire effective (tolérante, aucune erreur possible) :
//!
//! ```text
//! sequence := or_expr*                       -- AND implicite ; `AND` déjà retiré par le lexer
//! or_expr  := unary ( ('OR' | '|') unary )*
//! unary    := '-'* atom                      -- parité des `-` : `--a` = `a`
//! atom     := '(' sequence ')' | '{' or_expr* '}' | field ':' value | phrase | word
//! value    := '(' sequence ')' | '{' or_expr* '}' | phrase | word
//! ```
//!
//! **Priorité : `OR` lie plus fort que l'AND implicite**, comme Gmail :
//! `a b OR c d` = `a AND (b OR c) AND d` (et non `(a b) OR (c d)`). C'est un écart assumé
//! à la grammaire indicative de la spec §5, conforme au comportement réel de Gmail.
//!
//! Dans un groupe de valeur (`from:(a b)`, `is:{unread starred}`), les termes nus prennent
//! l'opérateur du groupe ; les opérateurs explicites internes gardent le leur.
//!
//! Profondeur d'imbrication bornée à [`MAX_DEPTH`] : au-delà, les groupes sont aplatis
//! (avertissement) — aucune récursion non bornée sur une entrée arbitraire.

use std::collections::HashSet;
use std::iter::Peekable;
use std::vec::IntoIter;

use super::lexer::{Op, Token};
use super::values::{parse_date_start, parse_relative_secs, parse_size};
use super::{Node, ParseContext, Term, TextField, Warnings};

const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Paren,
    Brace,
}

impl Group {
    fn closes(self, tok: &Token) -> bool {
        matches!(
            (self, tok),
            (Group::Paren, Token::RParen) | (Group::Brace, Token::RBrace)
        )
    }
}

/// Valeur brute d'un terme ou d'un opérateur.
enum Value {
    Word(String),
    Phrase(String),
}

impl Value {
    fn raw(&self) -> &str {
        match self {
            Value::Word(s) | Value::Phrase(s) => s,
        }
    }
}

struct Parser<'a> {
    tokens: Peekable<IntoIter<Token>>,
    depth: usize,
    ctx: &'a ParseContext,
    warnings: &'a mut Warnings,
}

/// Construit l'AST final (jamais d'erreur ; `MatchAll` pour une requête sans clause).
pub(super) fn parse_tokens(
    tokens: Vec<Token>,
    ctx: &ParseContext,
    warnings: &mut Warnings,
) -> Node {
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
        depth: 0,
        ctx,
        warnings,
    };
    let root = parser
        .parse_sequence(Op::Text(TextField::Any), None)
        .unwrap_or(Node::MatchAll);
    finalize(root)
}

impl Parser<'_> {
    fn next_is(&mut self, pred: impl FnOnce(&Token) -> bool) -> bool {
        self.tokens.peek().is_some_and(pred)
    }

    /// Suite de clauses jusqu'au fermant de `group` (ou fin). AND implicite, ou OR pour `{…}`.
    fn parse_sequence(&mut self, op: Op, group: Option<Group>) -> Option<Node> {
        let mut items = Vec::new();
        loop {
            match self.tokens.peek() {
                None => {
                    match group {
                        Some(Group::Paren) => self.warnings.push("Parenthèse non fermée".into()),
                        Some(Group::Brace) => self.warnings.push("Accolade non fermée".into()),
                        None => {}
                    }
                    break;
                }
                Some(tok @ (Token::RParen | Token::RBrace)) => {
                    if group.is_some_and(|g| g.closes(tok)) {
                        self.tokens.next();
                        break;
                    }
                    let msg = if matches!(tok, Token::RParen) {
                        "Parenthèse fermante sans ouverture (ignorée)"
                    } else {
                        "Accolade fermante sans ouverture (ignorée)"
                    };
                    self.warnings.push(msg.into());
                    self.tokens.next();
                }
                Some(_) => items.extend(self.parse_or(op)),
            }
        }
        match group {
            Some(Group::Brace) => build_or(items),
            _ => build_and(items),
        }
    }

    fn parse_or(&mut self, op: Op) -> Option<Node> {
        if self.next_is(|t| *t == Token::Or) {
            while self.next_is(|t| *t == Token::Or) {
                self.tokens.next();
            }
            self.warnings.push("OR sans terme à gauche (ignoré)".into());
        }
        let mut alternatives = Vec::new();
        alternatives.extend(self.parse_unary(op));
        while self.next_is(|t| *t == Token::Or) {
            while self.next_is(|t| *t == Token::Or) {
                self.tokens.next();
            }
            if self
                .tokens
                .peek()
                .is_none_or(|t| matches!(t, Token::RParen | Token::RBrace))
            {
                self.warnings.push("OR sans terme à droite (ignoré)".into());
                break;
            }
            alternatives.extend(self.parse_unary(op));
        }
        build_or(alternatives)
    }

    fn parse_unary(&mut self, op: Op) -> Option<Node> {
        let mut negated = false;
        while self.next_is(|t| *t == Token::Not) {
            self.tokens.next();
            negated = !negated;
        }
        let atom = self.parse_atom(op)?;
        Some(if negated { negate(atom) } else { atom })
    }

    fn parse_atom(&mut self, op: Op) -> Option<Node> {
        // Les fermants et OR sont gérés par l'appelant : ne pas les consommer ici.
        if self.next_is(|t| matches!(t, Token::RParen | Token::RBrace | Token::Or)) {
            return None;
        }
        match self.tokens.next()? {
            Token::Word(w) => self.value_node(op, Value::Word(w)),
            Token::Phrase(p) => self.value_node(op, Value::Phrase(p)),
            Token::Field(field_op) => self.parse_field_value(field_op),
            Token::LParen => self.parse_group(op, Group::Paren),
            Token::LBrace => self.parse_group(op, Group::Brace),
            Token::Not | Token::Or | Token::RParen | Token::RBrace => None,
        }
    }

    fn parse_field_value(&mut self, op: Op) -> Option<Node> {
        match self.tokens.peek() {
            Some(Token::Word(_) | Token::Phrase(_)) => match self.tokens.next()? {
                Token::Word(w) => self.value_node(op, Value::Word(w)),
                Token::Phrase(p) => self.value_node(op, Value::Phrase(p)),
                _ => None,
            },
            Some(Token::LParen) => {
                self.tokens.next();
                self.parse_group(op, Group::Paren)
            }
            Some(Token::LBrace) => {
                self.tokens.next();
                self.parse_group(op, Group::Brace)
            }
            _ => {
                self.warnings
                    .push(format!("Valeur manquante pour {}: (ignoré)", op.name()));
                None
            }
        }
    }

    /// Le jeton ouvrant est déjà consommé.
    fn parse_group(&mut self, op: Op, group: Group) -> Option<Node> {
        if self.depth >= MAX_DEPTH {
            self.warnings.push(format!(
                "Imbrication trop profonde : groupes aplatis au-delà de {MAX_DEPTH} niveaux"
            ));
            return None;
        }
        self.depth += 1;
        let node = self.parse_sequence(op, Some(group));
        self.depth -= 1;
        node
    }

    fn value_node(&mut self, op: Op, value: Value) -> Option<Node> {
        match op {
            Op::Text(field) => self.text_node(field, value),
            Op::Has => match value.raw().to_lowercase().as_str() {
                "attachment" => Some(Node::HasAttachment),
                "nouserlabels" => {
                    self.warnings
                        .push("has:nouserlabels n'est pas pris en charge (ignoré)".into());
                    None
                }
                _ => self.unsupported(op, &value),
            },
            Op::Is => match value.raw().to_lowercase().as_str() {
                "unread" => Some(any_label(UNREAD)),
                "read" => Some(negate(any_label(UNREAD))),
                "starred" => Some(any_label(STARRED)),
                "important" => Some(any_label(IMPORTANT)),
                _ => self.unsupported(op, &value),
            },
            Op::In => match value.raw().to_lowercase().as_str() {
                "inbox" => Some(any_label(INBOX)),
                "sent" => Some(any_label(SENT)),
                "drafts" | "draft" => Some(any_label(DRAFTS)),
                "spam" => Some(any_label(SPAM)),
                "trash" => Some(any_label(TRASH)),
                "anywhere" => Some(Node::MatchAll),
                // Gmail accepte `in:<libellé>` : traité comme `label:<libellé>`.
                _ => self.text_node(TextField::Label, value),
            },
            Op::Before | Op::After => {
                let Some(ts) = parse_date_start(value.raw(), self.ctx.zone) else {
                    self.warnings.push(format!(
                        "Date invalide pour {}: : \"{}\"",
                        op.name(),
                        value.raw()
                    ));
                    return None;
                };
                Some(if op == Op::After {
                    Node::DateRange {
                        from: Some(ts),
                        to: None,
                    }
                } else {
                    Node::DateRange {
                        from: None,
                        to: Some(ts),
                    }
                })
            }
            Op::OlderThan | Op::NewerThan => {
                let Some(ts) =
                    parse_relative_secs(value.raw()).and_then(|d| self.ctx.now.checked_sub(d))
                else {
                    self.warnings.push(format!(
                        "Durée invalide pour {}: : \"{}\" (attendu : un nombre suivi de d, w, m ou y)",
                        op.name(),
                        value.raw()
                    ));
                    return None;
                };
                Some(if op == Op::NewerThan {
                    Node::DateRange {
                        from: Some(ts),
                        to: None,
                    }
                } else {
                    Node::DateRange {
                        from: None,
                        to: Some(ts),
                    }
                })
            }
            Op::Larger | Op::Smaller => {
                let Some(bytes) = parse_size(value.raw()) else {
                    self.warnings.push(format!(
                        "Taille invalide pour {}: : \"{}\" (attendu : 10M, 500K, 1G ou un nombre d'octets)",
                        op.name(),
                        value.raw()
                    ));
                    return None;
                };
                Some(if op == Op::Larger {
                    Node::SizeRange {
                        larger_than: Some(bytes),
                        smaller_than: None,
                    }
                } else {
                    Node::SizeRange {
                        larger_than: None,
                        smaller_than: Some(bytes),
                    }
                })
            }
            Op::Thread | Op::Tag | Op::Folder => {
                let raw = value.raw().trim();
                if raw.is_empty() {
                    self.warnings
                        .push(format!("Valeur manquante pour {}: (ignoré)", op.name()));
                    return None;
                }
                let raw = raw.to_string();
                Some(match op {
                    Op::Tag => Node::Tag(raw),
                    Op::Folder => Node::Folder(raw),
                    _ => Node::Thread(raw),
                })
            }
        }
    }

    fn unsupported(&mut self, op: Op, value: &Value) -> Option<Node> {
        self.warnings.push(format!(
            "Valeur non prise en charge pour {}: : \"{}\" (ignoré)",
            op.name(),
            value.raw()
        ));
        None
    }

    fn text_node(&mut self, field: TextField, value: Value) -> Option<Node> {
        // Les libellés gardent leur casse (le pliage est fait par l'index).
        let keep_case = field == TextField::Label;
        let normalize = |s: &str| {
            if keep_case {
                s.to_string()
            } else {
                s.to_lowercase()
            }
        };
        let term = match value {
            Value::Word(w) => {
                let base = w.trim_end_matches('*');
                if !base.chars().any(char::is_alphanumeric) {
                    self.ignored_term(&w);
                    return None;
                }
                if base.len() < w.len() {
                    Term::Prefix(normalize(base))
                } else {
                    Term::Word(normalize(base))
                }
            }
            Value::Phrase(p) => {
                if p.is_empty() {
                    return None;
                }
                if !p.chars().any(char::is_alphanumeric) {
                    self.ignored_term(&p);
                    return None;
                }
                Term::Phrase(p)
            }
        };
        Some(Node::Text { field, term })
    }

    fn ignored_term(&mut self, raw: &str) {
        self.warnings.push(format!(
            "Terme ignoré (aucune lettre ni chiffre) : \"{raw}\""
        ));
    }
}

// Libellés système Gmail tels qu'ils apparaissent dans `X-Gmail-Labels` selon la langue du
// compte exporté (anglais, français). Miroir de `SYSTEM` dans `src/lib/labels.ts` : garder les
// deux tables alignées. L'index compare les libellés entiers, casse et accents pliés.
const UNREAD: &[&str] = &["Unread", "Non lus"];
const STARRED: &[&str] = &["Starred", "Suivis"];
const IMPORTANT: &[&str] = &["Important"];
const INBOX: &[&str] = &["Inbox", "Boîte de réception"];
const SENT: &[&str] = &["Sent", "Envoyés", "Messages envoyés"];
const DRAFTS: &[&str] = &["Drafts", "Draft", "Brouillons"];
const SPAM: &[&str] = &["Spam"];
const TRASH: &[&str] = &["Trash", "Corbeille"];

/// Un des libellés `names` (un seul → le libellé lui-même).
fn any_label(names: &[&str]) -> Node {
    match names {
        [one] => label(one),
        many => Node::Or(many.iter().map(|n| label(n)).collect()),
    }
}

fn label(name: &str) -> Node {
    Node::Text {
        field: TextField::Label,
        term: Term::Word(name.to_string()),
    }
}

/// Négation avec élimination de la double négation.
fn negate(node: Node) -> Node {
    match node {
        Node::Not(inner) => *inner,
        other => Node::Not(Box::new(other)),
    }
}

/// AND aplati : sous-AND fusionnés, `MatchAll` absorbé, une seule clause → la clause.
fn build_and(items: Vec<Node>) -> Option<Node> {
    let mut out = Vec::with_capacity(items.len());
    let mut saw_all = false;
    for item in items {
        match item {
            Node::And(children) => out.extend(children),
            Node::MatchAll => saw_all = true,
            other => out.push(other),
        }
    }
    match out.len() {
        0 => saw_all.then_some(Node::MatchAll),
        1 => out.pop(),
        _ => Some(Node::And(out)),
    }
}

/// OR aplati : sous-OR fusionnés, `MatchAll` absorbant, une seule alternative → elle-même.
fn build_or(items: Vec<Node>) -> Option<Node> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Node::Or(children) => out.extend(children),
            Node::MatchAll => return Some(Node::MatchAll),
            other => out.push(other),
        }
    }
    match out.len() {
        0 => None,
        1 => out.pop(),
        _ => Some(Node::Or(out)),
    }
}

/// Rend chaque négation évaluable par l'index : un `Not` n'apparaît que dans un `And`
/// contenant au moins une clause positive (`MatchAll` ajouté au besoin).
fn finalize(root: Node) -> Node {
    match root {
        not @ Node::Not(_) => Node::And(vec![Node::MatchAll, anchor_negations(not)]),
        other => anchor_negations(other),
    }
}

fn anchor_negations(node: Node) -> Node {
    match node {
        Node::And(children) => {
            let mut children: Vec<Node> = children.into_iter().map(anchor_negations).collect();
            if children.iter().all(|c| matches!(c, Node::Not(_))) {
                children.insert(0, Node::MatchAll);
            }
            Node::And(children)
        }
        Node::Or(children) => Node::Or(
            children
                .into_iter()
                .map(|c| match c {
                    not @ Node::Not(_) => Node::And(vec![Node::MatchAll, anchor_negations(not)]),
                    other => anchor_negations(other),
                })
                .collect(),
        ),
        Node::Not(inner) => Node::Not(Box::new(anchor_negations(*inner))),
        other => other,
    }
}

/// Termes positifs de texte (hors libellés), forme brute, dédoublonnés, ordre d'apparition.
pub(super) fn highlight_terms(root: &Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    collect_highlights(root, true, &mut out, &mut seen);
    out
}

fn collect_highlights(
    node: &Node,
    positive: bool,
    out: &mut Vec<String>,
    seen: &mut HashSet<String>,
) {
    match node {
        Node::And(children) | Node::Or(children) => {
            for child in children {
                collect_highlights(child, positive, out, seen);
            }
        }
        Node::Not(inner) => collect_highlights(inner, !positive, out, seen),
        Node::Text { field, term } if positive && *field != TextField::Label => {
            let (Term::Word(s) | Term::Phrase(s) | Term::Prefix(s)) = term;
            if seen.insert(s.clone()) {
                out.push(s.clone());
            }
        }
        _ => {}
    }
}
