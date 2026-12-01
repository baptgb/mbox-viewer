//! Lexer tolérant : découpe la requête en jetons sans jamais échouer.
//!
//! Règles :
//! - séparateurs : espaces (Unicode, y compris insécables), `(` `)` `{` `}` `|` et guillemets ;
//! - phrases entre guillemets droits ou typographiques (`"…"`, `“…”`, `« … »`, `„…“`) ;
//!   guillemets non fermés → la phrase court jusqu'à la fin (avertissement) ;
//! - `champ:` reconnu (insensible à la casse) → jeton `Field` ; la valeur qui le suit
//!   immédiatement (sans espace) est lue telle quelle : `from:-x`, `subject:OR`, `from:a:b` ;
//! - `-` en début de jeton suivi d'un terme → négation ; `-` isolé → ignoré ;
//! - `OR` (majuscules uniquement, comme Gmail) et `|` → disjonction ; `AND` → ignoré ;
//! - un deux-points sans opérateur connu reste dans le mot (`http://x`, `12:30`) ; si le
//!   préfixe ressemble à un opérateur (lettres uniquement), un avertissement est émis.

use super::{AnnotationOperator, TextField, Warnings};

/// Opérateur reconnu (`champ:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Text(TextField),
    Has,
    Is,
    In,
    Before,
    After,
    OlderThan,
    NewerThan,
    Larger,
    Smaller,
    Thread,
    Tag,
    Folder,
}

impl Op {
    /// `name` doit être déjà en minuscules.
    fn from_name(name: &str) -> Option<Op> {
        Some(match name {
            "from" => Op::Text(TextField::From),
            "to" => Op::Text(TextField::To),
            "cc" => Op::Text(TextField::Cc),
            "bcc" => Op::Text(TextField::Bcc),
            "subject" => Op::Text(TextField::Subject),
            "body" => Op::Text(TextField::Body),
            "filename" => Op::Text(TextField::Filename),
            "label" => Op::Text(TextField::Label),
            "has" => Op::Has,
            "is" => Op::Is,
            "in" => Op::In,
            "before" => Op::Before,
            "after" => Op::After,
            "older_than" => Op::OlderThan,
            "newer_than" => Op::NewerThan,
            "larger" => Op::Larger,
            "smaller" => Op::Smaller,
            "thread" => Op::Thread,
            "tag" => Op::Tag,
            "folder" => Op::Folder,
            _ => return None,
        })
    }

    /// Nom de l'opérateur tel qu'écrit par l'utilisateur (sans `:`).
    pub(super) fn name(self) -> &'static str {
        match self {
            Op::Text(field) => field.as_str(),
            Op::Has => "has",
            Op::Is => "is",
            Op::In => "in",
            Op::Before => "before",
            Op::After => "after",
            Op::OlderThan => "older_than",
            Op::NewerThan => "newer_than",
            Op::Larger => "larger",
            Op::Smaller => "smaller",
            Op::Thread => "thread",
            Op::Tag => "tag",
            Op::Folder => "folder",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Token {
    /// Mot brut (casse d'origine).
    Word(String),
    /// Contenu d'une phrase, sans guillemets, espaces de bord retirés.
    Phrase(String),
    Field(Op),
    Or,
    Not,
    LParen,
    RParen,
    LBrace,
    RBrace,
}

const OPEN_QUOTES: [char; 4] = ['"', '“', '«', '„'];
const CLOSE_QUOTES: [char; 4] = ['"', '”', '»', '“'];

fn is_quote(c: char) -> bool {
    OPEN_QUOTES.contains(&c) || CLOSE_QUOTES.contains(&c)
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '{' | '}' | '|') || is_quote(c)
}

/// Le préfixe avant `:` ressemble-t-il à un opérateur (mais inconnu) ?
fn looks_like_unknown_operator(name: &str, rest: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphabetic() || c == '_')
        && !rest.is_empty()
        && !rest.starts_with("//")
}

pub(super) fn tokenize(input: &str, warnings: &mut Warnings) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    // Vrai quand le jeton courant suit immédiatement un `champ:` (c'est sa valeur).
    let mut value_mode = false;

    'outer: while i < len {
        let c = chars[i];
        if c.is_whitespace() {
            value_mode = false;
            i += 1;
            continue;
        }
        let in_value = std::mem::take(&mut value_mode);
        match c {
            '(' => tokens.push(Token::LParen),
            ')' => tokens.push(Token::RParen),
            '{' => tokens.push(Token::LBrace),
            '}' => tokens.push(Token::RBrace),
            '|' => tokens.push(Token::Or),
            c if OPEN_QUOTES.contains(&c) => {
                let start = i + 1;
                let end = chars[start..]
                    .iter()
                    .position(|ch| CLOSE_QUOTES.contains(ch))
                    .map(|p| start + p);
                let content_end = end.unwrap_or(len);
                if end.is_none() {
                    warnings.push(
                        "Guillemets non fermés : la phrase s'étend jusqu'à la fin de la requête"
                            .into(),
                    );
                }
                let content: String = chars[start..content_end].iter().collect();
                tokens.push(Token::Phrase(content.trim().to_string()));
                i = end.map_or(len, |e| e + 1);
                continue;
            }
            // Guillemet fermant orphelin : ignoré.
            c if CLOSE_QUOTES.contains(&c) => {}
            '-' if !in_value => {
                let negates = chars.get(i + 1).is_some_and(|&n| {
                    !n.is_whitespace() && !matches!(n, ')' | '}' | '|' | '”' | '»')
                });
                if negates {
                    tokens.push(Token::Not);
                }
            }
            _ => {
                let start = i;
                let mut colon: Option<usize> = None;
                while i < len && !is_delimiter(chars[i]) {
                    if chars[i] == ':' && !in_value && colon.is_none() {
                        colon = Some(i);
                        let name: String = chars[start..i].iter().collect();
                        if let Some(op) = Op::from_name(&name.to_lowercase()) {
                            tokens.push(Token::Field(op));
                            value_mode = true;
                            i += 1;
                            continue 'outer;
                        }
                    }
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                if in_value {
                    tokens.push(Token::Word(word));
                    continue;
                }
                match word.as_str() {
                    "OR" => tokens.push(Token::Or),
                    "AND" => {}
                    _ => {
                        if let Some(colon) = colon {
                            let name: String = chars[start..colon].iter().collect();
                            let rest: String = chars[colon + 1..i].iter().collect();
                            if looks_like_unknown_operator(&name, &rest) {
                                warnings.push(format!(
                                    "Opérateur inconnu « {name}: » : \"{word}\" est recherché comme texte"
                                ));
                            }
                        }
                        tokens.push(Token::Word(word));
                    }
                }
                continue;
            }
        }
        i += 1;
    }
    tokens
}

/// Voir [`super::rename_annotation_term`]. Parcours identique à [`tokenize`] (mêmes délimiteurs,
/// phrases et valeurs d'opérateurs), mais qui garde la position des valeurs à remplacer.
pub(super) fn rename_annotation_term(
    input: &str,
    operator: AnnotationOperator,
    old: &str,
    new: &str,
) -> Option<String> {
    let wanted_op = match operator {
        AnnotationOperator::Tag => Op::Tag,
        AnnotationOperator::Folder => Op::Folder,
    };
    let wanted = old.trim().to_lowercase();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    // Plages `[début, fin)` (en caractères) des valeurs à remplacer.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < len {
        let c = chars[i];
        if c.is_whitespace() || is_delimiter(c) && !OPEN_QUOTES.contains(&c) {
            i += 1;
            continue;
        }
        if OPEN_QUOTES.contains(&c) {
            i = phrase_end(&chars, i);
            continue;
        }
        // Mot (éventuellement `champ:` suivi immédiatement de sa valeur).
        let start = i;
        let mut field: Option<Op> = None;
        while i < len && !is_delimiter(chars[i]) {
            if chars[i] == ':' {
                let name: String = chars[start..i].iter().collect();
                let name = name.trim_start_matches('-').to_lowercase();
                field = Op::from_name(&name);
                i += 1;
                break;
            }
            i += 1;
        }
        let Some(op) = field else {
            // Mot sans opérateur reconnu : un deux-points éventuel reste dans le mot.
            while i < len && !is_delimiter(chars[i]) {
                i += 1;
            }
            continue;
        };
        // Valeur : phrase, ou mot lu tel quel (deux-points compris) jusqu'au délimiteur.
        let value_start = i;
        let (value, value_end) = match chars.get(i) {
            Some(q) if OPEN_QUOTES.contains(q) => {
                let end = phrase_end(&chars, i);
                let close = if end > i + 1 && end <= len && CLOSE_QUOTES.contains(&chars[end - 1]) {
                    end - 1
                } else {
                    end
                };
                (chars[i + 1..close.max(i + 1)].iter().collect::<String>(), end)
            }
            _ => {
                while i < len && !is_delimiter(chars[i]) {
                    i += 1;
                }
                (chars[value_start..i].iter().collect::<String>(), i)
            }
        };
        i = value_end;
        if op == wanted_op && !value.trim().is_empty() && value.trim().to_lowercase() == wanted {
            spans.push((value_start, value_end));
        }
    }
    if spans.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(input.len() + new.len() + 2);
    let mut last = 0;
    for (start, end) in spans {
        out.extend(&chars[last..start]);
        out.push('"');
        out.push_str(new.trim());
        out.push('"');
        last = end;
    }
    out.extend(&chars[last..]);
    Some(out)
}

/// Position qui suit la phrase ouverte en `open` (guillemet fermant compris ; fin de la
/// requête si elle n'est pas fermée).
fn phrase_end(chars: &[char], open: usize) -> usize {
    chars[open + 1..]
        .iter()
        .position(|ch| CLOSE_QUOTES.contains(ch))
        .map_or(chars.len(), |p| open + 1 + p + 1)
}
