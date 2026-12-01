//! Tokenizers de l'index (spec §4).
//!
//! - `text` : `SimpleTokenizer` → `RemoveLongFilter(64)` → `LowerCaser` → `AsciiFoldingFilter`.
//! - `email` : découpe en « morceaux » (adresses, mots du nom) puis émet le morceau entier, la
//!   partie locale, le domaine et les sous-parties alphanumériques, en minuscules pliées.
//! - `filename` : nom complet + sous-parties alphanumériques (dont l'extension).
//! - `label` : découpe sur les virgules uniquement ; chaque label est UN token plié.
//!
//! Les tokenizers custom ne sont pas persistés par tantivy : `register_all` doit être appelé à
//! chaque ouverture/création d'index.

use tantivy::tokenizer::{
    AsciiFoldingFilter, LowerCaser, RawTokenizer, RemoveLongFilter, SimpleTokenizer, TextAnalyzer,
    Token, TokenStream, Tokenizer, TokenizerManager,
};

pub const TEXT_TOKENIZER: &str = "text";
pub const EMAIL_TOKENIZER: &str = "email";
pub const FILENAME_TOKENIZER: &str = "filename";
pub const LABEL_TOKENIZER: &str = "label";

/// Longueur maximale (octets) d'un token de texte libre.
const TEXT_TOKEN_MAX_LEN: usize = 64;
/// Longueur maximale (octets) d'un token d'adresse / nom de fichier / label.
const LONG_TOKEN_MAX_LEN: usize = 256;

/// Enregistre les quatre analyseurs custom dans le gestionnaire de l'index.
pub fn register_all(manager: &TokenizerManager) {
    manager.register(TEXT_TOKENIZER, text_analyzer());
    manager.register(EMAIL_TOKENIZER, email_analyzer());
    manager.register(FILENAME_TOKENIZER, filename_analyzer());
    manager.register(LABEL_TOKENIZER, label_analyzer());
}

pub fn text_analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(TEXT_TOKEN_MAX_LEN))
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build()
}

pub fn email_analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(EmailTokenizer)
        .filter(RemoveLongFilter::limit(LONG_TOKEN_MAX_LEN))
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build()
}

pub fn filename_analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(FilenameTokenizer)
        .filter(RemoveLongFilter::limit(LONG_TOKEN_MAX_LEN))
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build()
}

pub fn label_analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(LabelTokenizer)
        .filter(RemoveLongFilter::limit(LONG_TOKEN_MAX_LEN))
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build()
}

/// Minuscules + pliage ASCII d'une chaîne entière (sans découpe).
pub fn fold(text: &str) -> String {
    let mut analyzer = TextAnalyzer::builder(RawTokenizer::default())
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build();
    let mut stream = analyzer.token_stream(text);
    let mut out = String::new();
    while let Some(token) = stream.next() {
        out.push_str(&token.text);
    }
    out
}

/// Textes des tokens produits par `analyzer` sur `text`, dans l'ordre.
pub fn tokens_of(analyzer: &mut TextAnalyzer, text: &str) -> Vec<String> {
    let mut stream = analyzer.token_stream(text);
    let mut out = Vec::new();
    while let Some(token) = stream.next() {
        out.push(token.text.clone());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Découpe en morceaux (partagée entre indexation et requête)
// ---------------------------------------------------------------------------------------------

/// Caractères de liaison autorisés à l'intérieur d'un morceau (adresse, identifiant).
fn is_joiner(c: char) -> bool {
    matches!(c, '@' | '.' | '_' | '-' | '+' | '\'')
}

fn is_chunk_char(c: char) -> bool {
    c.is_alphanumeric() || is_joiner(c)
}

/// Un morceau de texte et ses sous-parties alphanumériques (plages d'octets dans le texte source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub range: std::ops::Range<usize>,
    pub parts: Vec<std::ops::Range<usize>>,
    /// Plage de la partie locale (avant le premier `@`) si c'est une adresse.
    pub local: Option<std::ops::Range<usize>>,
    /// Plage du domaine (après le premier `@`) si c'est une adresse.
    pub domain: Option<std::ops::Range<usize>>,
    /// Index de la première sous-partie appartenant au domaine.
    pub domain_first_part: usize,
}

/// Sous-parties alphanumériques de `text[range]`.
fn alnum_parts(text: &str, range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    let mut parts = Vec::new();
    let mut start: Option<usize> = None;
    let slice = &text[range.clone()];
    for (i, c) in slice.char_indices() {
        if c.is_alphanumeric() {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            parts.push(range.start + s..range.start + i);
        }
    }
    if let Some(s) = start {
        parts.push(range.start + s..range.end);
    }
    parts
}

/// Retire les caractères de liaison en tête et en queue d'une plage.
fn trim_joiners(text: &str, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let slice = &text[range.clone()];
    let trimmed_start = slice.trim_start_matches(is_joiner);
    let start = range.start + (slice.len() - trimmed_start.len());
    let trimmed = trimmed_start.trim_end_matches(is_joiner);
    start..start + trimmed.len()
}

/// Découpe `text` en morceaux séparés par tout caractère qui n'est ni alphanumérique ni un
/// caractère de liaison (`@ . _ - + '`).
pub fn split_chunks(text: &str) -> Vec<Chunk> {
    let mut raw_ranges = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if is_chunk_char(c) {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            raw_ranges.push(s..i);
        }
    }
    if let Some(s) = start {
        raw_ranges.push(s..text.len());
    }

    let mut chunks = Vec::new();
    for raw in raw_ranges {
        let range = trim_joiners(text, raw);
        if range.is_empty() {
            continue;
        }
        let parts = alnum_parts(text, range.clone());
        if parts.is_empty() {
            continue;
        }
        let mut local = None;
        let mut domain = None;
        let mut domain_first_part = parts.len();
        if let Some(at) = text[range.clone()].find('@') {
            let at_abs = range.start + at;
            let l = trim_joiners(text, range.start..at_abs);
            let d = trim_joiners(text, at_abs + 1..range.end);
            if !l.is_empty() && !d.is_empty() {
                domain_first_part = parts
                    .iter()
                    .position(|p| p.start >= d.start)
                    .unwrap_or(parts.len());
                local = Some(l);
                domain = Some(d);
            }
        }
        chunks.push(Chunk {
            range,
            parts,
            local,
            domain,
            domain_first_part,
        });
    }
    chunks
}

fn make_token(text: &str, range: &std::ops::Range<usize>, position: usize) -> Token {
    Token {
        offset_from: range.start,
        offset_to: range.end,
        position,
        text: text[range.clone()].to_string(),
        position_length: 1,
    }
}

/// Flux de tokens pré-calculés.
pub struct VecTokenStream {
    tokens: Vec<Token>,
    cursor: Option<usize>,
    empty: Token,
}

impl VecTokenStream {
    fn new(tokens: Vec<Token>) -> Self {
        VecTokenStream {
            tokens,
            cursor: None,
            empty: Token::default(),
        }
    }
}

impl TokenStream for VecTokenStream {
    fn advance(&mut self) -> bool {
        let next = self.cursor.map_or(0, |c| c.saturating_add(1));
        self.cursor = Some(next);
        next < self.tokens.len()
    }

    fn token(&self) -> &Token {
        match self.cursor {
            Some(c) if c < self.tokens.len() => &self.tokens[c],
            _ => &self.empty,
        }
    }

    fn token_mut(&mut self) -> &mut Token {
        match self.cursor {
            Some(c) if c < self.tokens.len() => &mut self.tokens[c],
            _ => &mut self.empty,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// email
// ---------------------------------------------------------------------------------------------

/// Tokenizer des champs d'adresses (`from`, `to`, `cc`, `bcc`).
///
/// Pour `Jean Dupont <Jean.Dupont@Example.com>` (avant minuscules/pliage) émet :
/// `Jean`@0, `Dupont`@1, `Jean.Dupont@Example.com`@2, `Jean.Dupont`@2, `Jean`@2, `Dupont`@3,
/// `Example.com`@4, `Example`@4, `com`@5. Les positions sont croissantes, si bien que les
/// phrases (`"jean dupont"`, `"dupont example com"`) fonctionnent.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmailTokenizer;

impl Tokenizer for EmailTokenizer {
    type TokenStream<'a> = VecTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> VecTokenStream {
        let mut tokens = Vec::new();
        let mut position = 0usize;
        for chunk in split_chunks(text) {
            if chunk.parts.len() == 1 {
                tokens.push(make_token(text, &chunk.parts[0], position));
                position += 1;
                continue;
            }
            tokens.push(make_token(text, &chunk.range, position));
            if let Some(local) = &chunk.local {
                let local_parts = chunk.domain_first_part;
                if local_parts > 1 {
                    tokens.push(make_token(text, local, position));
                }
            }
            let domain_multi = chunk.parts.len().saturating_sub(chunk.domain_first_part) > 1;
            for (i, part) in chunk.parts.iter().enumerate() {
                if i == chunk.domain_first_part
                    && domain_multi
                    && let Some(domain) = &chunk.domain
                {
                    tokens.push(make_token(text, domain, position + i));
                }
                tokens.push(make_token(text, part, position + i));
            }
            position += chunk.parts.len();
        }
        VecTokenStream::new(tokens)
    }
}

// ---------------------------------------------------------------------------------------------
// filename
// ---------------------------------------------------------------------------------------------

/// Tokenizer des noms de pièces jointes : nom complet (trim) @0 puis sous-parties alphanumériques
/// @0, @1, … (l'extension est la dernière sous-partie).
#[derive(Clone, Copy, Debug, Default)]
pub struct FilenameTokenizer;

impl Tokenizer for FilenameTokenizer {
    type TokenStream<'a> = VecTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> VecTokenStream {
        let mut tokens = Vec::new();
        let trimmed = text.trim();
        let start = text.len() - text.trim_start().len();
        let full = start..start + trimmed.len();
        let parts = alnum_parts(text, full.clone());
        if parts.is_empty() {
            return VecTokenStream::new(tokens);
        }
        let single_part_is_full = parts.len() == 1 && parts[0] == full;
        if !single_part_is_full {
            tokens.push(make_token(text, &full, 0));
        }
        for (i, part) in parts.iter().enumerate() {
            tokens.push(make_token(text, part, i));
        }
        VecTokenStream::new(tokens)
    }
}

// ---------------------------------------------------------------------------------------------
// label
// ---------------------------------------------------------------------------------------------

/// Tokenizer des labels : découpe sur `,` uniquement, trim ; chaque label est un token.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelTokenizer;

impl Tokenizer for LabelTokenizer {
    type TokenStream<'a> = VecTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> VecTokenStream {
        let mut tokens = Vec::new();
        let mut offset = 0usize;
        for piece in text.split(',') {
            let lead = piece.len() - piece.trim_start().len();
            let trimmed = piece.trim();
            if !trimmed.is_empty() {
                let start = offset + lead;
                let range = start..start + trimmed.len();
                let position = tokens.len();
                tokens.push(make_token(text, &range, position));
            }
            offset += piece.len() + 1;
        }
        VecTokenStream::new(tokens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens_with_pos(analyzer: &mut TextAnalyzer, text: &str) -> Vec<(String, usize)> {
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        while let Some(t) = stream.next() {
            out.push((t.text.clone(), t.position));
        }
        out
    }

    #[test]
    fn text_tokenizer_lowercases_and_folds() {
        let mut a = text_analyzer();
        assert_eq!(
            tokens_of(&mut a, "Réunion de l'ÉTÉ"),
            vec!["reunion", "de", "l", "ete"]
        );
    }

    #[test]
    fn text_tokenizer_drops_long_tokens() {
        let mut a = text_analyzer();
        let long = "a".repeat(80);
        assert_eq!(
            tokens_of(&mut a, &format!("court {long} fin")),
            vec!["court", "fin"]
        );
    }

    #[test]
    fn email_tokenizer_emits_name_address_and_subparts() {
        let mut a = email_analyzer();
        let toks = tokens_of(&mut a, "Jean Dupont <Jean.Dupont@Example.com>");
        for expected in [
            "jean",
            "dupont",
            "jean.dupont@example.com",
            "jean.dupont",
            "example.com",
            "example",
        ] {
            assert!(
                toks.contains(&expected.to_string()),
                "manque {expected}: {toks:?}"
            );
        }
        assert!(toks.iter().all(|t| t.chars().all(|c| !c.is_uppercase())));
    }

    #[test]
    fn email_tokenizer_positions_are_non_decreasing() {
        let mut a = email_analyzer();
        let toks = tokens_with_pos(&mut a, "Jean Dupont <jean.dupont@mail.example.com>, a@b.fr");
        let positions: Vec<usize> = toks.iter().map(|(_, p)| *p).collect();
        assert!(positions.windows(2).all(|w| w[0] <= w[1]), "{toks:?}");
        // Les mots du nom sont consécutifs (phrases possibles).
        assert_eq!(toks[0], ("jean".to_string(), 0));
        assert_eq!(toks[1], ("dupont".to_string(), 1));
    }

    #[test]
    fn email_tokenizer_folds_accents_in_names() {
        let mut a = email_analyzer();
        let toks = tokens_of(&mut a, "Hélène Müller <helene@exemple.fr>");
        assert!(toks.contains(&"helene".to_string()));
        assert!(toks.contains(&"muller".to_string()));
        assert!(toks.contains(&"exemple.fr".to_string()));
    }

    #[test]
    fn filename_tokenizer_full_name_parts_and_extension() {
        let mut a = filename_analyzer();
        let toks = tokens_of(&mut a, "Rapport_Final 2024.PDF");
        assert_eq!(toks[0], "rapport_final 2024.pdf");
        for expected in ["rapport", "final", "2024", "pdf"] {
            assert!(
                toks.contains(&expected.to_string()),
                "manque {expected}: {toks:?}"
            );
        }
    }

    #[test]
    fn label_tokenizer_splits_on_commas_only() {
        let mut a = label_analyzer();
        assert_eq!(
            tokens_of(
                &mut a,
                "Catégorie: Réseaux sociaux, Important ,Boîte de réception"
            ),
            vec![
                "categorie: reseaux sociaux",
                "important",
                "boite de reception"
            ]
        );
    }

    #[test]
    fn fold_lowercases_and_folds_whole_string() {
        assert_eq!(fold("Réseaux Sociaux"), "reseaux sociaux");
    }

    #[test]
    fn split_chunks_detects_address_parts() {
        let text = "x <Jean.Dupont@Example.com>";
        let chunks = split_chunks(text);
        assert_eq!(chunks.len(), 2);
        let c = &chunks[1];
        assert_eq!(&text[c.range.clone()], "Jean.Dupont@Example.com");
        assert_eq!(c.local.clone().map(|r| &text[r]), Some("Jean.Dupont"));
        assert_eq!(c.domain.clone().map(|r| &text[r]), Some("Example.com"));
        assert_eq!(c.domain_first_part, 2);
    }

    #[test]
    fn tokenizers_never_panic_on_odd_input() {
        let inputs = [
            "",
            " ",
            "@",
            "@@..",
            "a@",
            "@b",
            ",,,",
            "é@ü.",
            "\u{0}<>\u{fffd}",
            "-.-",
        ];
        for input in inputs {
            let _ = tokens_of(&mut email_analyzer(), input);
            let _ = tokens_of(&mut filename_analyzer(), input);
            let _ = tokens_of(&mut label_analyzer(), input);
            let _ = tokens_of(&mut text_analyzer(), input);
        }
    }
}
