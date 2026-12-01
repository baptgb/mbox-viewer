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
//!   Un message joint (`message/rfc822`) sans nom prend `<sujet>.eml` comme `filename`.
//! - `attached_text` : texte cherchable des messages joints (transfert « en pièce jointe »,
//!   rebonds) — sujet, adresses, corps, noms de leurs pièces jointes, récursivement et borné.
//!   Il n'est pas affiché (`text_body` reste le corps du message lui-même) ; l'index le
//!   cherche avec le corps.
//!
//! Précisions d'implémentation (compatibles avec le contrat) :
//! - Identifiants (`message_id`, `in_reply_to`, `references`) sans chevrons `<>`.
//! - `text_body`/`html_body` : fins de ligne CRLF normalisées en LF dans `text_body` ;
//!   des parties `text/plain` toutes vides comptent comme « aucune » (repli HTML).
//!   `html_body` = concaténation des parties `text/html` du corps, méta-charset réécrit en UTF-8.
//! - `subject` vide ou blanc → `None`.
//! - Un message sans aucun en-tête analysable garde son contenu (UTF-8 lossy) dans `text_body`
//!   pour rester cherchable ; tous les autres champs restent vides.
//! - `Attachment::is_inline` = image (`image/*`) dont le `Content-ID` est référencé par `cid:`
//!   dans le HTML du corps (comparaison insensible à la casse, `%XX` décodés — RFC 2392), donc
//!   affichée dans le corps. La disposition `inline` seule ne suffit pas : une partie non
//!   référencée (photo « inline » d'Apple Mail dans un message texte, PDF d'un
//!   `multipart/related`…) ou qui n'est pas une image reste une vraie pièce jointe.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

use mail_parser::decoders::charsets::Charset;
use mail_parser::{
    AddressList, HeaderForm, HeaderName, MessageParser, MessagePart, MessageRef, PartId, PartKind,
};
use memchr::memmem;
use serde::{Deserialize, Serialize};

use super::envelope::envelope_timestamp;
use crate::error::{AppError, Result};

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
    /// Texte cherchable des messages joints (`message/rfc822`), non affiché.
    pub attached_text: Option<String>,
    /// Tous les en-têtes, décodés, dans l'ordre du message.
    pub headers: Vec<Header>,
    /// Taille du message brut en octets.
    pub size: u64,
}

/// Analyseur partagé (`Send + Sync`, configuration par défaut de mail-parser).
static PARSER: LazyLock<MessageParser> = LazyLock::new(MessageParser::new);

const GMAIL_LABELS: &str = "X-Gmail-Labels";
const GMAIL_THREAD_ID: &str = "X-GM-THRID";
/// Taille maximale conservée comme `text_body` pour un message sans en-tête analysable.
const MAX_DEGRADED_TEXT: usize = 1024 * 1024;
/// Taille maximale (octets) de `attached_text`.
const MAX_ATTACHED_TEXT: usize = 1024 * 1024;
/// Profondeur maximale de messages joints explorés (message joint dans un message joint…).
const MAX_ATTACHED_DEPTH: usize = 3;

/// Retire un niveau de `>` devant les lignes `>From ` (mboxrd). Retourne `Borrowed` si rien à faire.
pub fn unescape_mboxrd(raw: &[u8]) -> Cow<'_, [u8]> {
    if memmem::find(raw, b">From ").is_none() {
        return Cow::Borrowed(raw);
    }
    let mut out: Option<Vec<u8>> = None;
    let mut line_start = 0usize;
    while let Some(rest) = raw.get(line_start..).filter(|r| !r.is_empty()) {
        let line_len = memchr::memchr(b'\n', rest).map_or(rest.len(), |i| i + 1);
        let line = rest.get(..line_len).unwrap_or(rest);
        let quotes = line.iter().take_while(|b| **b == b'>').count();
        let escaped = quotes > 0 && line.get(quotes..).is_some_and(|l| l.starts_with(b"From "));
        if escaped {
            let buf = out.get_or_insert_with(|| {
                let mut v = Vec::with_capacity(raw.len());
                v.extend_from_slice(raw.get(..line_start).unwrap_or_default());
                v
            });
            buf.extend_from_slice(line.get(1..).unwrap_or_default());
        } else if let Some(buf) = out.as_mut() {
            buf.extend_from_slice(line);
        }
        line_start += line_len;
    }
    out.map_or(Cow::Borrowed(raw), Cow::Owned)
}

/// Analyse un message brut (enveloppe `From ` optionnelle en tête). Ne retourne jamais d'erreur.
pub fn parse_message(raw: &[u8]) -> ParsedMessage {
    let (envelope, content) = prepare(raw);
    let envelope_date = envelope.and_then(envelope_timestamp);
    let mut parsed = ParsedMessage {
        size: raw.len() as u64,
        date: envelope_date,
        ..ParsedMessage::default()
    };

    let Some(message) = PARSER.parse(content.as_ref()) else {
        // Aucun en-tête ni ligne vide : on garde le texte (borné) pour qu'il reste cherchable.
        parsed.text_body = degraded_text(&content);
        return parsed;
    };
    let root = message.root();
    let headers = root.headers();

    parsed.headers = headers
        .iter()
        .map(|h| Header {
            name: h.raw_name().to_owned(),
            value: decode_header_text(&h),
        })
        .collect();
    parsed.message_id = non_empty(root.message_id());
    parsed.in_reply_to = root.in_reply_to().and_then(|list| non_empty(list.first()));
    parsed.references = root
        .references()
        .map(|list| list.iter().filter_map(|id| non_empty(Some(id))).collect())
        .unwrap_or_default();
    parsed.gmail_thread_id = headers
        .get(GMAIL_THREAD_ID)
        .map(|h| decode_header_text(&h))
        .filter(|v| !v.is_empty());
    parsed.from = addresses(root.from());
    parsed.to = addresses(root.to());
    parsed.cc = addresses(root.cc());
    parsed.bcc = addresses(root.bcc());
    parsed.reply_to = addresses(root.reply_to());
    parsed.subject = non_empty(root.subject());
    parsed.date_raw = headers
        .get(HeaderName::Date)
        .map(|h| decode_header_text(&h))
        .filter(|v| !v.is_empty());
    parsed.date = root
        .date()
        .filter(|d| d.is_valid())
        .map(|d| d.to_timestamp())
        .or(envelope_date);
    parsed.labels = headers
        .get(GMAIL_LABELS)
        .map(|h| split_labels(&decode_header_text(&h)))
        .unwrap_or_default();

    let html = html_body(root);
    parsed.text_body = text_body(root, html.as_deref());
    if parsed.headers.is_empty() && parsed.text_body.is_none() {
        parsed.text_body = degraded_text(&content);
    }
    parsed.attachments = collect_attachments(root, html.as_deref())
        .into_iter()
        .map(|(_, a)| a)
        .collect();
    parsed.html_body = html;
    let mut attached = String::new();
    collect_attached_text(root, 1, &mut attached);
    if !attached.trim().is_empty() {
        parsed.attached_text = Some(attached);
    }
    parsed
}

/// Ajoute à `out` (borné à `MAX_ATTACHED_TEXT`) le texte des messages joints à `message`.
fn collect_attached_text(message: MessageRef<'_>, depth: usize, out: &mut String) {
    if depth > MAX_ATTACHED_DEPTH {
        return;
    }
    for part in message.parts() {
        if out.len() >= MAX_ATTACHED_TEXT {
            return;
        }
        let Some(nested) = part.nested() else {
            continue;
        };
        let mut pieces: Vec<String> = Vec::new();
        pieces.extend(non_empty(nested.subject()));
        for list in [nested.from(), nested.to(), nested.cc()] {
            for a in addresses(list) {
                pieces.extend(a.name);
                pieces.extend(a.address);
            }
        }
        let html = html_body(nested);
        pieces.extend(text_body(nested, html.as_deref()));
        pieces.extend(
            collect_attachments(nested, html.as_deref())
                .into_iter()
                .filter_map(|(_, a)| a.filename),
        );
        for piece in pieces {
            push_bounded(out, &piece);
        }
        collect_attached_text(nested, depth + 1, out);
    }
}

fn push_bounded(out: &mut String, text: &str) {
    if out.len() >= MAX_ATTACHED_TEXT {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    let room = MAX_ATTACHED_TEXT.saturating_sub(out.len());
    let mut end = text.len().min(room);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(text.get(..end).unwrap_or_default());
}

/// Pièces jointes du message (mêmes positions et descriptions que
/// `ParsedMessage::attachments`), sans extraire les corps texte et HTML affichables.
pub fn list_attachments(raw: &[u8]) -> Vec<Attachment> {
    let (_, content) = prepare(raw);
    let Some(message) = PARSER.parse(content.as_ref()) else {
        return Vec::new();
    };
    let root = message.root();
    let html = html_body(root);
    collect_attachments(root, html.as_deref())
        .into_iter()
        .map(|(_, a)| a)
        .collect()
}

/// Décode la pièce jointe `index` (position dans `ParsedMessage::attachments`).
pub fn attachment_bytes(raw: &[u8], index: usize) -> Result<(Attachment, Vec<u8>)> {
    attachments_bytes(raw, &[index])
        .pop()
        .unwrap_or(Err(AppError::AttachmentNotFound(index)))
}

/// Décode plusieurs pièces jointes en **une seule** analyse du message (au lieu d'une analyse
/// par appel à [`attachment_bytes`]). Un résultat par indice demandé, dans le même ordre.
pub fn attachments_bytes(raw: &[u8], indices: &[usize]) -> Vec<Result<(Attachment, Vec<u8>)>> {
    let (_, content) = prepare(raw);
    let Some(message) = PARSER.parse(content.as_ref()) else {
        return indices
            .iter()
            .map(|i| Err(AppError::AttachmentNotFound(*i)))
            .collect();
    };
    let root = message.root();
    let html = html_body(root);
    let attachments = collect_attachments(root, html.as_deref());
    indices
        .iter()
        .map(|&index| {
            let (part_id, attachment) = attachments
                .get(index)
                .ok_or(AppError::AttachmentNotFound(index))?;
            let part = message
                .part(*part_id)
                .ok_or(AppError::AttachmentNotFound(index))?;
            Ok((attachment.clone(), part.decoded().into_owned()))
        })
        .collect()
}

/// En-tête d'état des dossiers Thunderbird (drapeaux hexadécimaux).
const MOZILLA_STATUS: &[u8] = b"x-mozilla-status";
/// Drapeau « expunged » de `X-Mozilla-Status` : message supprimé, dossier non compacté.
const MOZILLA_EXPUNGED: u32 = 0x0008;
/// Octets d'en-têtes examinés au plus par [`is_expunged`].
const MAX_STATUS_SCAN: usize = 256 * 1024;

/// Message supprimé par Thunderbird mais encore présent dans le fichier (dossier non compacté) :
/// en-tête `X-Mozilla-Status` (casse ignorée, hors `X-Mozilla-Status2`) dont la valeur
/// hexadécimale porte le bit `0x0008`. Seuls les en-têtes (avant la première ligne vide, au plus
/// 256 Kio) sont examinés ; une valeur illisible vaut « non supprimé ».
pub fn is_expunged(raw: &[u8]) -> bool {
    let (_, content) = split_envelope(raw);
    let headers = content.get(..content.len().min(MAX_STATUS_SCAN)).unwrap_or(content);
    for line in headers.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            break;
        }
        let Some(colon) = memchr::memchr(b':', line) else {
            continue;
        };
        let (name, value) = (line.get(..colon).unwrap_or_default(), line.get(colon + 1..).unwrap_or_default());
        if !name.trim_ascii_end().eq_ignore_ascii_case(MOZILLA_STATUS) {
            continue;
        }
        let flags = std::str::from_utf8(value.trim_ascii())
            .ok()
            .filter(|v| !v.is_empty() && v.len() <= 8)
            .and_then(|v| u32::from_str_radix(v, 16).ok());
        return flags.is_some_and(|f| f & MOZILLA_EXPUNGED != 0);
    }
    false
}

/// Charset de repli des octets 8 bits non déclarés (sur-ensemble usuel d'ISO-8859-1).
const FALLBACK_CHARSET: &[u8] = b"windows-1252";

/// Décode `bytes` : UTF-8 s'il est valide, sinon `fallback` (windows-1252 par défaut).
fn decode_8bit<'a>(bytes: Cow<'a, [u8]>, fallback: Option<Charset>) -> Cow<'a, str> {
    let fallback = fallback.or_else(|| Charset::from_label(FALLBACK_CHARSET));
    match bytes {
        Cow::Borrowed(b) => match std::str::from_utf8(b) {
            Ok(text) => Cow::Borrowed(text),
            Err(_) => match fallback {
                Some(charset) => Cow::Owned(charset.decode(b).into_owned()),
                None => String::from_utf8_lossy(b),
            },
        },
        Cow::Owned(v) => match String::from_utf8(v) {
            Ok(text) => Cow::Owned(text),
            Err(e) => {
                let b = e.into_bytes();
                Cow::Owned(match fallback {
                    Some(charset) => charset.decode(&b).into_owned(),
                    None => String::from_utf8_lossy(&b).into_owned(),
                })
            }
        },
    }
}

/// Charset déclaré fiable (connu, autre que US-ASCII, que des mailers mal configurés
/// annoncent pour de l'UTF-8 ou du Latin-1).
fn reliable_charset(label: Option<&str>) -> Option<Charset> {
    let label = label?.trim().trim_matches('"');
    let unreliable = label.is_empty()
        || ["us-ascii", "ascii", "us_ascii", "ansi_x3.4-1968"]
            .iter()
            .any(|l| l.eq_ignore_ascii_case(label));
    if unreliable {
        return None;
    }
    Charset::from_label(label.as_bytes())
}

/// Texte d'une partie : charset déclaré s'il est fiable ; sinon (absent, US-ASCII, inconnu)
/// UTF-8 si les octets en sont, windows-1252 à défaut.
fn part_text<'m>(part: &MessagePart<'m>) -> Option<Cow<'m, str>> {
    let label = part.content_type().and_then(|ct| ct.attribute("charset"));
    if reliable_charset(label).is_some() || !part.is_text() {
        return part.text();
    }
    Some(decode_8bit(part.decoded(), None))
}

/// Les lignes d'en-tête 8 bits brutes (hors RFC 2047) qui ne sont pas de l'UTF-8 valide sont
/// converties depuis le charset de la partie racine s'il est fiable, sinon windows-1252.
fn transcode_raw_headers(content: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    let header_end = memmem::find(&content, b"\n\n")
        .or_else(|| memmem::find(&content, b"\n\r\n"))
        .map_or(content.len(), |i| i + 1);
    let Some(headers) = content.get(..header_end) else {
        return content;
    };
    if std::str::from_utf8(headers).is_ok() {
        return content;
    }
    let fallback = root_charset(headers).filter(|c| *c != Charset::Utf8);
    let mut fixed = Vec::with_capacity(content.len() + 64);
    for line in headers.split_inclusive(|b| *b == b'\n') {
        if std::str::from_utf8(line).is_ok() {
            fixed.extend_from_slice(line);
        } else {
            fixed.extend_from_slice(decode_8bit(Cow::Borrowed(line), fallback).as_bytes());
        }
    }
    fixed.extend_from_slice(content.get(header_end..).unwrap_or_default());
    Cow::Owned(fixed)
}

/// `charset=` du `Content-Type` racine, s'il est fiable.
fn root_charset(headers: &[u8]) -> Option<Charset> {
    let lower = headers.to_ascii_lowercase();
    let ct = memmem::find(&lower, b"\ncontent-type:")
        .map(|i| i + 1)
        .or_else(|| lower.starts_with(b"content-type:").then_some(0))?;
    let rest = lower.get(ct..)?;
    // Valeur de l'en-tête, lignes de continuation comprises.
    let mut end = 0usize;
    while let Some(nl) = rest.get(end..).and_then(|r| memchr::memchr(b'\n', r)) {
        end += nl + 1;
        if !rest.get(end).is_some_and(|b| *b == b' ' || *b == b'\t') {
            break;
        }
    }
    let value = rest.get(..end.max(1)).unwrap_or(rest);
    let at = memmem::find(value, b"charset=")? + b"charset=".len();
    let label: Vec<u8> = value
        .get(at..)?
        .iter()
        .copied()
        .skip_while(|b| *b == b'"')
        .take_while(|b| !matches!(b, b'"' | b';') && !b.is_ascii_whitespace())
        .collect();
    reliable_charset(std::str::from_utf8(&label).ok())
}

/// Texte (UTF-8 lossy, borné) d'un message sans en-tête analysable ; `None` s'il est blanc.
fn degraded_text(content: &[u8]) -> Option<String> {
    let bounded = content
        .get(..content.len().min(MAX_DEGRADED_TEXT))
        .unwrap_or_default();
    let text = String::from_utf8_lossy(bounded);
    (!text.trim().is_empty()).then(|| normalize_newlines(text.into_owned()))
}

/// Ligne d'en-tête `nom: valeur` (nom sans espace ni contrôle, espaces tolérés avant `:`).
fn is_header_line(line: &[u8]) -> bool {
    let name_len = line
        .iter()
        .position(|b| *b == b':' || *b <= b' ' || *b == 0x7f)
        .unwrap_or(line.len());
    name_len > 0
        && line
            .get(name_len..)
            .map(|rest| rest.trim_ascii_start())
            .is_some_and(|rest| rest.starts_with(b":"))
}

/// Garantit une ligne vide entre les en-têtes et le corps : si le bloc d'en-têtes se termine
/// par une ligne qui n'est ni un en-tête, ni une continuation, ni vide (corps collé aux
/// en-têtes, frontière MIME juste après `Content-Type`), une ligne vide est insérée devant
/// elle, sinon mail-parser jetterait ces lignes. Sans aucun en-tête, `content` est inchangé.
fn ensure_header_separator(content: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    let mut line_start = 0usize;
    let mut seen_header = false;
    let split_at = loop {
        let Some(rest) = content.get(line_start..).filter(|r| !r.is_empty()) else {
            return content;
        };
        let line_len = memchr::memchr(b'\n', rest).map_or(rest.len(), |i| i + 1);
        let line = rest.get(..line_len).unwrap_or(rest);
        let trimmed = line
            .strip_suffix(b"\n")
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .unwrap_or(line);
        if trimmed.is_empty() {
            return content;
        }
        let continuation = seen_header && matches!(trimmed.first(), Some(b' ' | b'\t'));
        if !continuation && !is_header_line(trimmed) {
            if !seen_header {
                // Aucun en-tête : message dégradé, traité par le repli `degraded_text`.
                return content;
            }
            break line_start;
        }
        seen_header = true;
        line_start += line_len;
    };
    let newline: &[u8] = if memmem::find(&content, b"\r\n").is_some() {
        b"\r\n"
    } else {
        b"\n"
    };
    let mut fixed = Vec::with_capacity(content.len() + 2);
    fixed.extend_from_slice(content.get(..split_at).unwrap_or_default());
    fixed.extend_from_slice(newline);
    fixed.extend_from_slice(content.get(split_at..).unwrap_or_default());
    Cow::Owned(fixed)
}

/// Enveloppe éventuelle et contenu prêt pour mail-parser (dé-échappement mboxrd, ligne vide
/// en-têtes/corps garantie, en-têtes 8 bits convertis). Partagé par `parse_message` et
/// `attachments_bytes` pour que les indices de pièces jointes coïncident.
fn prepare(raw: &[u8]) -> (Option<&[u8]>, Cow<'_, [u8]>) {
    let (envelope, content) = split_envelope(raw);
    let content = transcode_raw_headers(ensure_header_separator(unescape_mboxrd(content)));
    (envelope, content)
}

/// Sépare la ligne d'enveloppe (contenu après `From `, sans fin de ligne) du reste du message.
/// Une première ligne `From:`/`From :` (en-tête RFC 5322) n'est pas une enveloppe.
fn split_envelope(raw: &[u8]) -> (Option<&[u8]>, &[u8]) {
    let Some(rest) = raw.strip_prefix(b"From ") else {
        return (None, raw);
    };
    if rest.iter().find(|b| **b != b' ' && **b != b'\t') == Some(&b':') {
        return (None, raw);
    }
    let (line, content) = match memchr::memchr(b'\n', rest) {
        Some(eol) => (
            rest.get(..eol).unwrap_or_default(),
            rest.get(eol + 1..).unwrap_or_default(),
        ),
        None => (rest, &[][..]),
    };
    let line_len = line.iter().rposition(|b| *b != b'\r').map_or(0, |i| i + 1);
    (Some(line.get(..line_len).unwrap_or_default()), content)
}

/// Valeur d'en-tête dépliée, mots encodés RFC 2047 décodés, espaces de bord retirés.
fn decode_header_text(header: &mail_parser::Header<'_>) -> String {
    let parsed = header.parse_as(HeaderForm::Text);
    parsed
        .value()
        .as_text()
        .map(|t| t.trim().to_owned())
        .unwrap_or_default()
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn addresses(list: Option<AddressList<'_>>) -> Vec<Address> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .map(|mailbox| Address {
            name: non_empty(mailbox.name()),
            address: non_empty(mailbox.address()).map(|a| a.to_lowercase()),
        })
        .filter(|a| a.name.is_some() || a.address.is_some())
        .collect()
}

/// Découpe `X-Gmail-Labels` sur les virgules hors guillemets ; trim, sans vide, dédoublonné.
fn split_labels(value: &str) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    let mut push = |label: &str| {
        let label = label.trim();
        if !label.is_empty() && !labels.iter().any(|l| l == label) {
            labels.push(label.to_owned());
        }
    };
    let mut current = String::new();
    let mut in_quotes = false;
    for c in value.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                push(&current);
                current.clear();
            }
            _ => current.push(c),
        }
    }
    push(&current);
    labels
}

fn normalize_newlines(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text
    }
}

fn html_body(root: MessageRef<'_>) -> Option<String> {
    let parts: Vec<Cow<'_, str>> = root
        .html_body()
        .filter(|p| matches!(p.kind(), PartKind::Html))
        .filter_map(|p| p.html_utf8())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn text_body(root: MessageRef<'_>, html: Option<&str>) -> Option<String> {
    let parts: Vec<Cow<'_, str>> = root
        .text_body()
        .filter(|p| matches!(p.kind(), PartKind::Text))
        .filter_map(|p| part_text(&p))
        .collect();
    if parts.iter().any(|p| !p.trim().is_empty()) {
        return Some(normalize_newlines(parts.join("\n")));
    }
    let text = mail_parser::html_to_text(html?);
    (!text.trim().is_empty()).then(|| normalize_newlines(text))
}

/// Parties non-corps du message racine, dans l'ordre du document (messages imbriqués :
/// la partie `message/rfc822` elle-même, pas son contenu).
fn collect_attachments(root: MessageRef<'_>, html: Option<&str>) -> Vec<(PartId, Attachment)> {
    // Une seule passe sur le HTML (et non une recherche par partie : O(parties × HTML)).
    let referenced = html.map(referenced_cids).unwrap_or_default();
    root.parts()
        .filter(|part| match part.kind() {
            PartKind::Multipart => false,
            // Texte/HTML : pièce jointe seulement s'il n'est pas affiché comme corps.
            PartKind::Text | PartKind::Html => {
                part.is_attachment() && !part.in_text_body() && !part.in_html_body()
            }
            PartKind::Binary | PartKind::InlineBinary | PartKind::Message(_) => true,
        })
        .enumerate()
        .map(|(index, part)| (part.id(), describe_attachment(index, &part, &referenced)))
        .collect()
}

fn describe_attachment(
    index: usize,
    part: &MessagePart<'_>,
    referenced: &HashSet<String>,
) -> Attachment {
    let content_id = non_empty(
        part.content_id()
            .map(|id| id.trim_matches(|c| c == '<' || c == '>')),
    );
    let mime_type = mime_type(part);
    let cid_referenced = content_id
        .as_deref()
        .is_some_and(|id| referenced.contains(&id.to_lowercase()));
    let filename = non_empty(part.attachment_name()).or_else(|| {
        let subject = part.nested().and_then(|m| non_empty(m.subject()))?;
        // Nom de fichier par défaut d'un message joint : son sujet, sans séparateur de chemin.
        let safe: String = subject
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\') || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .take(120)
            .collect();
        Some(format!("{safe}.eml"))
    });
    Attachment {
        index,
        filename,
        is_inline: cid_referenced && mime_type.starts_with("image/"),
        mime_type,
        size: part.decoded_len() as u64,
        content_id,
    }
}

/// Caractères qui terminent une URL `cid:` dans du HTML/CSS.
fn ends_cid(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'(' | b')' | b'<' | b'>' | b'\\')
}

/// Ensemble des `Content-ID` référencés par une URL `cid:` dans `html`, en minuscules ; chaque
/// référence est ajoutée telle quelle et `%XX`-décodée (RFC 2392).
fn referenced_cids(html: &str) -> HashSet<String> {
    let bytes = html.as_bytes();
    let mut out = HashSet::new();
    let mut pos = 0usize;
    while let Some(found) = bytes
        .get(pos..)
        .and_then(|rest| memchr::memchr2(b'c', b'C', rest))
    {
        let start = pos + found;
        pos = start + 1;
        let is_cid = bytes
            .get(start..start + 4)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"cid:"));
        if !is_cid {
            continue;
        }
        let value_start = start + 4;
        let rest = bytes.get(value_start..).unwrap_or_default();
        let len = rest.iter().position(|b| ends_cid(*b)).unwrap_or(rest.len());
        let value = rest.get(..len).unwrap_or_default();
        pos = value_start + len;
        if value.is_empty() {
            continue;
        }
        let raw = String::from_utf8_lossy(value).to_lowercase();
        let decoded = String::from_utf8_lossy(&percent_decode(value)).to_lowercase();
        if decoded != raw {
            out.insert(decoded);
        }
        out.insert(raw);
    }
    out
}

/// Décode les séquences `%XX` (les `%` mal formés sont conservés tels quels).
fn percent_decode(input: &[u8]) -> Cow<'_, [u8]> {
    if !input.contains(&b'%') {
        return Cow::Borrowed(input);
    }
    let hex = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0usize;
    while let Some(&b) = input.get(i) {
        let pair = input
            .get(i + 1)
            .and_then(|h| hex(*h))
            .zip(input.get(i + 2).and_then(|l| hex(*l)));
        match pair {
            Some((h, l)) if b == b'%' => {
                out.push(h * 16 + l);
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    Cow::Owned(out)
}

fn mime_type(part: &MessagePart<'_>) -> String {
    match part.content_type() {
        Some(ct) => match ct.subtype() {
            Some(subtype) => format!("{}/{}", ct.ctype(), subtype).to_lowercase(),
            None => default_mime(part).to_owned(),
        },
        None => default_mime(part).to_owned(),
    }
}

fn default_mime(part: &MessagePart<'_>) -> &'static str {
    match part.kind() {
        PartKind::Text => "text/plain",
        PartKind::Html => "text/html",
        PartKind::Message(_) => "message/rfc822",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mbox::split_mbox_bytes;
    use std::path::PathBuf;

    fn fixture_bytes(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn fixture_messages(name: &str) -> Vec<Vec<u8>> {
        let data = fixture_bytes(name);
        split_mbox_bytes(&data)
            .into_iter()
            .map(|(o, l)| data[o as usize..(o + l) as usize].to_vec())
            .collect()
    }

    fn parse_fixture(name: &str) -> Vec<ParsedMessage> {
        fixture_messages(name)
            .iter()
            .map(|m| parse_message(m))
            .collect()
    }

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, mo, d)
            .and_then(|date| date.and_hms_opt(h, mi, s))
            .map(|n| n.and_utc().timestamp())
            .expect("date valide")
    }

    fn header<'a>(m: &'a ParsedMessage, name: &str) -> Option<&'a str> {
        m.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }

    fn xorshift(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    // ---------------------------------------------------------------- unescape_mboxrd

    #[test]
    fn unescape_is_borrowed_when_nothing_to_do() {
        let raw = b"Subject: x\n\nFrom the start, nothing escaped.\n>Fromage\n";
        assert!(matches!(unescape_mboxrd(raw), Cow::Borrowed(_)));
    }

    #[test]
    fn unescape_removes_exactly_one_level() {
        let raw = b">From a\n>>From b\n>>>From c\nx >From d\n>Fromage\n>From";
        let out = unescape_mboxrd(raw);
        assert_eq!(
            out.as_ref(),
            b"From a\n>From b\n>>From c\nx >From d\n>Fromage\n>From".as_slice()
        );
    }

    #[test]
    fn unescape_handles_crlf_and_last_line_without_newline() {
        let out = unescape_mboxrd(b"a\r\n>From x\r\n>>From y");
        assert_eq!(out.as_ref(), b"a\r\nFrom x\r\n>From y".as_slice());
    }

    // ---------------------------------------------------------------- découpage / enveloppe

    #[test]
    fn mboxrd_fixture_body_is_unescaped() {
        let messages = parse_fixture("mboxrd-escaped-from.mbox");
        let body = messages[0].text_body.as_deref().expect("corps");
        assert!(
            body.contains("\nFrom the beginning, it was escaped once."),
            "{body}"
        );
        assert!(body.contains("\n>From here, escaped twice."), "{body}");
        assert!(body.contains("\n>>From three levels."), "{body}");
        assert!(body.contains("a line with >From in the middle"), "{body}");
        assert_eq!(
            messages[1].in_reply_to.as_deref(),
            Some("mboxrd-1@example.com")
        );
    }

    #[test]
    fn from_lines_in_body_stay_in_the_body() {
        let messages = parse_fixture("from-in-body.mbox");
        let body = messages[0].text_body.as_deref().expect("corps");
        assert!(body.contains("From the archives of the project"));
        assert!(body.contains("From jane@example.org Wed Mar  6 09:00:00 2024\nmust stay"));
        assert!(body.contains("From here on, we do things differently"));
        assert_eq!(messages[1].subject.as_deref(), Some("Second message"));
    }

    #[test]
    fn crlf_messages_are_parsed_and_normalized() {
        let messages = parse_fixture("crlf.mbox");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].subject.as_deref(), Some("CRLF un"));
        assert_eq!(
            messages[0].text_body.as_deref().map(str::trim_end),
            Some("Corps un\ndeuxieme ligne")
        );
        let second = messages[1].text_body.as_deref().expect("corps");
        assert!(second.contains("\nFrom escaped in CRLF"), "{second:?}");
        assert!(!second.contains('\r'));
        assert_eq!(messages[2].date, Some(utc(2024, 2, 7, 12, 0, 0)));
    }

    #[test]
    fn envelope_variants_give_fallback_dates() {
        let messages = parse_fixture("envelope-variants.mbox");
        let dates: Vec<Option<i64>> = messages.iter().map(|m| m.date).collect();
        assert_eq!(
            dates,
            vec![
                Some(utc(2024, 1, 1, 0, 0, 0)),
                Some(utc(2024, 1, 1, 0, 0, 0)),
                Some(utc(2011, 7, 8, 12, 8, 34)),
                Some(utc(1996, 1, 3, 1, 5, 34)),
            ]
        );
        assert_eq!(
            messages[2].from[0].address.as_deref(),
            Some("mailer-daemon@example.com")
        );
    }

    #[test]
    fn message_without_envelope_is_parsed() {
        let m = parse_message(b"From: A <a@x.org>\r\nSubject: eml\r\n\r\nBody\r\n");
        assert_eq!(m.subject.as_deref(), Some("eml"));
        assert_eq!(m.from[0].address.as_deref(), Some("a@x.org"));
        assert_eq!(m.text_body.as_deref(), Some("Body\n"));
        assert_eq!(m.date, None);
    }

    #[test]
    fn obsolete_from_header_with_space_is_not_taken_for_an_envelope() {
        let m = parse_message(b"From : a@x.org\nSubject: obs\n\nb\n");
        assert_eq!(m.subject.as_deref(), Some("obs"));
    }

    #[test]
    fn size_is_raw_length_including_envelope() {
        for raw in fixture_messages("dates.mbox") {
            assert_eq!(parse_message(&raw).size, raw.len() as u64);
        }
    }

    // ---------------------------------------------------------------- en-têtes

    #[test]
    fn rfc2047_subjects_and_names_are_decoded() {
        let m = parse_fixture("rfc2047-subjects.mbox");
        assert_eq!(
            m[0].subject.as_deref(),
            Some("Réunion de l'équipe — été 2024")
        );
        assert_eq!(m[0].from[0].name.as_deref(), Some("François Pérez"));
        assert_eq!(
            m[0].from[0].address.as_deref(),
            Some("francois.perez@example.fr")
        );
        assert_eq!(m[0].to[0].name.as_deref(), Some("Renée Duböis"));
        assert_eq!(m[1].subject.as_deref(), Some("Café crème à la terrasse"));
        assert_eq!(
            m[1].from,
            vec![Address {
                name: None,
                address: Some("renee@example.de".into())
            }]
        );
        assert_eq!(m[2].subject.as_deref(), Some("Première partie et suite ✓"));
        assert_eq!(m[2].from[0].name.as_deref(), Some("Éloïse"));
    }

    #[test]
    fn headers_are_decoded_and_in_order() {
        let m = &parse_fixture("rfc2047-subjects.mbox")[0];
        let names: Vec<&str> = m.headers.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, vec!["From", "To", "Subject", "Date", "Message-ID"]);
        assert_eq!(header(m, "Subject"), Some("Réunion de l'équipe — été 2024"));
        assert_eq!(
            header(m, "From"),
            Some("François Pérez <Francois.Perez@Example.FR>")
        );
        assert_eq!(
            m.date_raw.as_deref(),
            Some("Fri, 10 May 2024 09:00:00 +0200")
        );
    }

    #[test]
    fn folded_header_is_unfolded() {
        let m = parse_message(
            b"Subject: a long\r\n  folded subject\r\nX-Custom: one\r\n\ttwo\r\n\r\nb",
        );
        assert_eq!(m.subject.as_deref(), Some("a long folded subject"));
        assert_eq!(header(&m, "X-Custom"), Some("one two"));
    }

    #[test]
    fn ids_have_no_angle_brackets() {
        let m = parse_message(
            b"Message-ID: <a@x>\nIn-Reply-To: <b@x>\nReferences: <c@x>\n <b@x>\n\nbody",
        );
        assert_eq!(m.message_id.as_deref(), Some("a@x"));
        assert_eq!(m.in_reply_to.as_deref(), Some("b@x"));
        assert_eq!(m.references, vec!["c@x".to_owned(), "b@x".to_owned()]);
    }

    #[test]
    fn duplicate_message_ids_are_both_reported() {
        let m = parse_fixture("duplicate-message-id.mbox");
        assert_eq!(m[0].message_id.as_deref(), Some("same-id@example.com"));
        assert_eq!(m[1].message_id, m[0].message_id);
        assert_ne!(m[0].subject, m[1].subject);
    }

    #[test]
    fn cc_bcc_reply_to_and_groups() {
        let m = parse_message(
            b"From: A <A@X.ORG>\nTo: Team: b@x.org, \"C, Jr\" <c@x.org>;\nCc: d@x.org\nBcc: <E@x.org>\n\
              Reply-To: \"Reply Desk\" <reply@x.org>\n\nbody",
        );
        assert_eq!(m.to.len(), 2);
        assert_eq!(
            m.to[1],
            Address {
                name: Some("C, Jr".into()),
                address: Some("c@x.org".into())
            }
        );
        assert_eq!(m.cc[0].address.as_deref(), Some("d@x.org"));
        assert_eq!(m.bcc[0].address.as_deref(), Some("e@x.org"));
        assert_eq!(m.reply_to[0].name.as_deref(), Some("Reply Desk"));
        assert_eq!(m.from[0].address.as_deref(), Some("a@x.org"));
    }

    // ---------------------------------------------------------------- dates

    #[test]
    fn date_fallbacks() {
        let m = parse_fixture("dates.mbox");
        assert_eq!(
            m[0].date,
            Some(utc(2024, 8, 13, 14, 15, 16)),
            "Date absente → enveloppe"
        );
        assert_eq!(m[0].date_raw, None);
        assert_eq!(
            m[1].date,
            Some(utc(2024, 8, 14, 7, 8, 9)),
            "Date invalide → enveloppe"
        );
        assert_eq!(m[1].date_raw.as_deref(), Some("le 14 aout vers midi"));
        assert_eq!(
            m[2].date,
            Some(utc(2024, 3, 5, 13, 30, 0)),
            "Date valide, fuseau +0100"
        );
    }

    #[test]
    fn no_date_and_no_envelope_gives_none() {
        assert_eq!(parse_message(b"Subject: x\n\nb").date, None);
        assert_eq!(parse_message(b"Date: garbage\nSubject: x\n\nb").date, None);
    }

    // ---------------------------------------------------------------- labels Gmail

    #[test]
    fn gmail_labels_and_thread_id() {
        let m = parse_fixture("gmail-labels.mbox");
        assert_eq!(
            m[0].labels,
            vec!["Inbox", "Important", "Catégorie: Réseaux sociaux"]
        );
        assert_eq!(m[0].gmail_thread_id.as_deref(), Some("1790000000000000001"));
        assert_eq!(
            m[1].labels,
            vec!["Ouvert", "Inbox", "Projets, perso", "Envoyés", "Important"]
        );
        assert_eq!(m[1].date, Some(utc(2024, 10, 1, 9, 0, 0)));
    }

    #[test]
    fn no_label_header_gives_empty_labels() {
        let m = parse_message(b"Subject: x\n\nb");
        assert!(m.labels.is_empty());
        assert_eq!(m.gmail_thread_id, None);
    }

    // ---------------------------------------------------------------- corps et charsets

    #[test]
    fn legacy_charsets_are_decoded() {
        let m = parse_fixture("legacy-charsets.mbox");
        assert_eq!(
            m[0].text_body.as_deref().map(str::trim),
            Some("Voilà le résumé : l'été est arrivé, à bientôt.")
        );
        assert_eq!(
            m[1].text_body.as_deref().map(str::trim),
            Some("Coût : 50 € — l’œuvre complète.")
        );
    }

    #[test]
    fn cjk_charsets_are_decoded() {
        let m = parse_fixture("cjk-charsets.mbox");
        assert_eq!(m.len(), 5);
        let expected = [
            ("件名", "山田", "こんにちは、世界。"),
            ("主题", "王伟", "你好世界"),
            ("お知らせ", "佐藤", "ありがとうございます"),
            ("안내", "김민수", "안녕하세요"),
            ("通知", "陳美玲", "謝謝你的幫忙"),
        ];
        for (msg, (subject, name, body)) in m.iter().zip(expected) {
            assert_eq!(msg.subject.as_deref(), Some(subject));
            assert_eq!(msg.from[0].name.as_deref(), Some(name));
            let text = msg.text_body.as_deref().expect("corps");
            assert_eq!(text.trim(), body);
            for value in [subject, name, text] {
                assert!(!value.contains(['\u{fffd}', '\u{1b}']), "{value:?}");
            }
        }
    }

    #[test]
    fn undeclared_or_mislabelled_8bit_text_falls_back_sensibly() {
        // En-têtes 8 bits bruts : charset de la partie racine.
        let m = parse_message(
            b"Subject: raw8bit \xe9t\xe9 caf\xe9\nFrom: Ren\xe9 <r@x>\n\
              Content-Type: text/plain; charset=iso-8859-1\nContent-Transfer-Encoding: 8bit\n\nr\xe9union\n",
        );
        assert_eq!(m.subject.as_deref(), Some("raw8bit été café"));
        assert_eq!(m.from[0].name.as_deref(), Some("René"));
        assert_eq!(m.text_body.as_deref(), Some("réunion\n"));
        // Sans Content-Type : windows-1252 pour les en-têtes comme pour le corps.
        let m = parse_message(b"Subject: \x93caf\xe9\x94\n\nr\xe9union caf\xe9 \x80\n");
        assert_eq!(m.subject.as_deref(), Some("“café”"));
        assert_eq!(m.text_body.as_deref(), Some("réunion café €\n"));
        // US-ASCII annoncé mais octets UTF-8 : UTF-8.
        let m = parse_message(
            "Subject: x\nContent-Type: text/plain; charset=us-ascii\n\nréunion café\n".as_bytes(),
        );
        assert_eq!(m.text_body.as_deref(), Some("réunion café\n"));
        // Mot encodé RFC 2047 et octets bruts sur la même ligne.
        let m = parse_message(b"Subject: =?iso-8859-1?q?caf=E9?= et \xe9t\xe9\n\nb\n");
        assert_eq!(m.subject.as_deref(), Some("café et été"));
        // UTF-8 brut valide dans les en-têtes : inchangé.
        let m = parse_message(
            "Subject: déjà UTF-8\nContent-Type: text/plain; charset=iso-8859-1\n\nx\n".as_bytes(),
        );
        assert_eq!(m.subject.as_deref(), Some("déjà UTF-8"));
    }

    #[test]
    fn nested_multipart_bodies_and_attachments() {
        let m = &parse_fixture("multipart-nested.mbox")[0];
        let text = m.text_body.as_deref().expect("texte");
        assert!(
            text.contains("Voici le rapport d'activité (version texte)."),
            "{text}"
        );
        assert!(!text.contains("version HTML"));
        let html = m.html_body.as_deref().expect("html");
        assert!(html.contains("<b>rapport d'activité</b>"));
        assert_eq!(m.attachments.len(), 2);
        let chart = &m.attachments[0];
        assert_eq!(chart.index, 0);
        assert_eq!(chart.filename.as_deref(), Some("chart.png"));
        assert_eq!(chart.mime_type, "image/png");
        assert_eq!(chart.content_id.as_deref(), Some("chart@example.fr"));
        assert!(chart.is_inline);
        assert_eq!(chart.size, 70);
        let pdf = &m.attachments[1];
        assert_eq!(
            (pdf.index, pdf.filename.as_deref(), pdf.mime_type.as_str()),
            (1, Some("rapport.pdf"), "application/pdf")
        );
        assert!(!pdf.is_inline);
        assert_eq!(pdf.content_id, None);
    }

    #[test]
    fn html_only_message_gets_text_from_html() {
        let m = &parse_fixture("attachments.mbox")[1];
        assert!(
            m.html_body
                .as_deref()
                .is_some_and(|h| h.contains("<img src=\"cid:logo@example.com\">"))
        );
        let text = m.text_body.as_deref().expect("texte dérivé");
        assert!(
            text.contains("Votre facture du mois est disponible."),
            "{text}"
        );
        assert!(!text.contains('<'));
    }

    #[test]
    fn html_to_text_skips_style_and_head() {
        let raw = b"Content-Type: text/html\n\n<html><head><title>T</title><style>.a{color:red}</style></head>\
                    <body><p>Bonjour&nbsp;&eacute;quipe</p><script>alert(1)</script></body></html>";
        let m = parse_message(raw);
        let text = m.text_body.expect("texte");
        assert!(text.contains("Bonjour"), "{text}");
        assert!(text.contains("équipe"), "{text}");
        assert!(
            !text.contains("color:red") && !text.contains("alert"),
            "{text}"
        );
    }

    #[test]
    fn empty_text_alternative_falls_back_to_html() {
        let raw = b"Content-Type: multipart/alternative; boundary=b\n\n--b\nContent-Type: text/plain\n\n\n\
                    --b\nContent-Type: text/html\n\n<p>Seulement en HTML</p>\n--b--\n";
        let m = parse_message(raw);
        assert_eq!(
            m.text_body.as_deref().map(str::trim),
            Some("Seulement en HTML")
        );
    }

    #[test]
    fn multiple_text_parts_are_joined_with_newline() {
        let raw =
            b"Content-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nun\n\
                    --b\nContent-Type: text/plain\n\ndeux\n--b--\n";
        let m = parse_message(raw);
        assert_eq!(m.text_body.as_deref(), Some("un\ndeux"));
        assert!(m.attachments.is_empty());
    }

    #[test]
    fn long_line_fixture_is_parsed() {
        let m = parse_fixture("long-line.mbox");
        let body = m[0].text_body.as_deref().expect("corps");
        assert!(body.len() > 1024 * 1024);
        assert!(body.trim_end().ends_with("END-OF-LONG-LINE"));
        assert_eq!(m[1].subject.as_deref(), Some("Apres la ligne geante"));
    }

    #[test]
    fn non_utf8_bytes_do_not_break_parsing() {
        let m = &parse_fixture("non-utf8.mbox")[0];
        assert_eq!(m.message_id.as_deref(), Some("non-utf8@example.com"));
        assert_eq!(m.from[0].address.as_deref(), Some("weird@example.com"));
        assert!(
            m.subject
                .as_deref()
                .is_some_and(|s| s.starts_with("Octets") && s.ends_with("invalides"))
        );
        let body = m.text_body.as_deref().expect("corps");
        assert!(
            body.contains('\u{FFFD}') && body.contains("fin."),
            "{body:?}"
        );
    }

    // ---------------------------------------------------------------- pièces jointes

    #[test]
    fn rfc2231_filenames_and_text_attachment() {
        let m = &parse_fixture("attachments.mbox")[0];
        assert_eq!(
            m.text_body.as_deref().map(str::trim),
            Some("Ci-joint mon CV.")
        );
        let names: Vec<Option<&str>> = m
            .attachments
            .iter()
            .map(|a| a.filename.as_deref())
            .collect();
        assert_eq!(
            names,
            vec![
                Some("résumé annuel 2024.pdf"),
                Some("notes.txt"),
                Some("lettre de motivation été.docx")
            ]
        );
        assert_eq!(m.attachments[1].mime_type, "text/plain");
        assert_eq!(m.attachments[2].mime_type, "application/octet-stream");
        assert!(m.attachments.iter().all(|a| !a.is_inline));
        assert!(m.attachments.iter().enumerate().all(|(i, a)| a.index == i));
    }

    #[test]
    fn inline_parts_with_content_id_and_disposition() {
        let m = &parse_fixture("attachments.mbox")[1];
        assert_eq!(m.attachments.len(), 2);
        let logo = &m.attachments[0];
        assert_eq!(logo.content_id.as_deref(), Some("logo@example.com"));
        assert!(logo.is_inline, "image référencée par cid:");
        let invoice = &m.attachments[1];
        assert_eq!(invoice.filename.as_deref(), Some("facture.pdf"));
        assert!(
            !invoice.is_inline,
            "Content-Disposition: inline mais non référencée par cid: → vraie pièce jointe"
        );
        assert_eq!(invoice.content_id.as_deref(), Some("facture@example.com"));
    }

    #[test]
    fn inline_disposition_with_content_id_in_text_only_message_is_an_attachment() {
        // Apple Mail / iOS : photo envoyée « inline » avec Content-Id, message texte seul.
        let raw = b"Content-Type: multipart/mixed; boundary=m1\n\n--m1\nContent-Type: text/plain\n\nVoici la photo.\n\
                    --m1\nContent-Type: image/jpeg; name=IMG_0042.jpg\nContent-Disposition: inline; filename=IMG_0042.jpg\n\
                    Content-Id: <5F2A-ABCD@example.com>\nContent-Transfer-Encoding: base64\n\n/9j/4AAQ\n--m1--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].filename.as_deref(), Some("IMG_0042.jpg"));
        assert_eq!(
            m.attachments[0].content_id.as_deref(),
            Some("5F2A-ABCD@example.com")
        );
        assert!(!m.attachments[0].is_inline);
    }

    #[test]
    fn unreferenced_part_of_multipart_related_is_an_attachment() {
        let raw = b"Content-Type: multipart/related; boundary=r\n\n--r\nContent-Type: text/html\n\n<p>Rapport</p>\n\
                    --r\nContent-Type: application/pdf; name=report.pdf\nContent-ID: <report@x>\n\
                    Content-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n--r--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].filename.as_deref(), Some("report.pdf"));
        assert!(!m.attachments[0].is_inline);
    }

    #[test]
    fn referenced_non_image_part_is_an_attachment() {
        // Apple Mail : `<img apple-inline src="cid:…">` sur un PDF, que le navigateur n'affiche pas.
        let raw = b"Content-Type: multipart/related; boundary=r\n\n--r\nContent-Type: text/html\n\n\
                    <img apple-inline=\"yes\" src=\"cid:pdf-1@x\">\n\
                    --r\nContent-Type: application/pdf; name=facture.pdf\nContent-Disposition: inline; filename=facture.pdf\n\
                    Content-ID: <pdf-1@x>\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n--r--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 1);
        assert!(!m.attachments[0].is_inline);
    }

    #[test]
    fn cid_reference_is_case_insensitive_and_percent_decoded() {
        let raw = b"Content-Type: multipart/related; boundary=r\n\n--r\nContent-Type: text/html\n\n\
                    <img src=\"CID:Logo%40Example.com\"><div style=\"background:url(cid:bg@x)\"></div>\n\
                    --r\nContent-Type: image/png\nContent-ID: <logo@example.com>\nContent-Transfer-Encoding: base64\n\niVBORw0KGgo=\n\
                    --r\nContent-Type: image/gif\nContent-ID: <bg@x>\nContent-Transfer-Encoding: base64\n\nR0lGODlh\n--r--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 2);
        assert!(
            m.attachments.iter().all(|a| a.is_inline),
            "{:?}",
            m.attachments
        );
    }

    #[test]
    fn unreferenced_content_id_with_attachment_disposition_is_not_inline() {
        let raw = b"Content-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/html\n\n<p>x</p>\n\
                    --b\nContent-Type: image/gif\nContent-Disposition: attachment; filename=a.gif\n\
                    Content-ID: <unused@x>\nContent-Transfer-Encoding: base64\n\nR0lGODlhAQABAAAAACw=\n--b--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 1);
        assert!(!m.attachments[0].is_inline);
        assert_eq!(m.attachments[0].content_id.as_deref(), Some("unused@x"));
    }

    #[test]
    fn attachment_bytes_are_decoded() {
        let raw = &fixture_messages("multipart-nested.mbox")[0];
        let (png, bytes) = attachment_bytes(raw, 0).expect("png");
        assert_eq!(png.filename.as_deref(), Some("chart.png"));
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(bytes.len() as u64, png.size);
        let (pdf, bytes) = attachment_bytes(raw, 1).expect("pdf");
        assert_eq!(pdf.index, 1);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert_eq!(parse_message(raw).attachments, vec![png, pdf]);
    }

    #[test]
    fn attachments_bytes_parses_once_and_matches_single_calls() {
        let raw = &fixture_messages("multipart-nested.mbox")[0];
        let batch = attachments_bytes(raw, &[1, 0, 7]);
        assert_eq!(batch.len(), 3);
        let single: Vec<_> = [1, 0]
            .iter()
            .map(|i| attachment_bytes(raw, *i).expect("pièce jointe"))
            .collect();
        assert_eq!(batch[0].as_ref().expect("pdf"), &single[0]);
        assert_eq!(batch[1].as_ref().expect("png"), &single[1]);
        assert_eq!(
            batch[2].as_ref().expect_err("hors bornes").kind(),
            "attachment_not_found"
        );
        assert!(attachments_bytes(b"", &[0]).iter().all(Result::is_err));
        assert!(attachments_bytes(raw, &[]).is_empty());
    }

    #[test]
    fn many_inline_parts_are_described_in_linear_time() {
        // 3 000 images à Content-ID + HTML de ~1 Mo : l'ancienne recherche par partie
        // (O(parties × HTML)) prenait plusieurs secondes.
        let parts = 3_000;
        let mut raw = String::from(
            "Content-Type: multipart/related; boundary=r\n\n--r\nContent-Type: text/html\n\n",
        );
        raw.push_str(&"<p>remplissage</p>".repeat(50_000));
        for i in 0..parts {
            raw.push_str(&format!("<img src=\"cid:img{i}@x\">"));
        }
        for i in 0..parts {
            raw.push_str(&format!(
                "\n--r\nContent-Type: image/gif\nContent-ID: <img{i}@x>\nContent-Transfer-Encoding: base64\n\nR0lGODlh"
            ));
        }
        raw.push_str("\n--r--\n");
        let started = std::time::Instant::now();
        let m = parse_message(raw.as_bytes());
        assert_eq!(m.attachments.len(), parts);
        assert!(m.attachments.iter().all(|a| a.is_inline));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn referenced_cids_extraction() {
        let set = referenced_cids("<img src=cid:a@x><img src='CID:B%40Y'> url(cid:c) cid: x");
        for id in ["a@x", "b%40y", "b@y", "c"] {
            assert!(set.contains(id), "{id} absent de {set:?}");
        }
        assert_eq!(set.len(), 4);
        assert_eq!(percent_decode(b"%zz%4").as_ref(), b"%zz%4");
        assert_eq!(percent_decode(b"%41%c3%a9").as_ref(), "Aé".as_bytes());
    }

    #[test]
    fn attachment_bytes_of_text_attachment_and_errors() {
        let raw = &fixture_messages("attachments.mbox")[0];
        let (notes, bytes) = attachment_bytes(raw, 1).expect("notes");
        assert_eq!(notes.filename.as_deref(), Some("notes.txt"));
        assert!(String::from_utf8_lossy(&bytes).contains("pièce jointe"));
        assert_eq!(
            attachment_bytes(raw, 3).expect_err("hors bornes").kind(),
            "attachment_not_found"
        );
        assert_eq!(
            attachment_bytes(b"", 0).expect_err("vide").kind(),
            "attachment_not_found"
        );
    }

    #[test]
    fn nested_message_is_one_attachment() {
        let raw = b"Subject: fwd\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nvoir ci-joint\n\
                    --b\nContent-Type: message/rfc822\n\nSubject: inner\nFrom: in@x.org\n\ninner body\n--b--\n";
        let m = parse_message(raw);
        assert_eq!(m.subject.as_deref(), Some("fwd"));
        assert_eq!(m.text_body.as_deref().map(str::trim), Some("voir ci-joint"));
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].mime_type, "message/rfc822");
        let (_, bytes) = attachment_bytes(raw, 0).expect("message imbriqué");
        assert!(String::from_utf8_lossy(&bytes).contains("Subject: inner"));
    }

    #[test]
    fn attached_message_content_is_searchable_but_not_displayed() {
        let raw = b"Subject: forwarded\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nsee fwd\n\
                    --b\nContent-Type: message/rfc822\n\nSubject: Inner subject\nFrom: Inner Person <in@x.org>\n\
                    Content-Type: multipart/mixed; boundary=c\n\n--c\nContent-Type: text/plain\n\ninner body unique-inner-word\n\
                    --c\nContent-Type: application/pdf; name=inner.pdf\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n--c--\n\
                    --b--\n";
        let m = parse_message(raw);
        assert_eq!(m.text_body.as_deref().map(str::trim), Some("see fwd"));
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(
            m.attachments[0].filename.as_deref(),
            Some("Inner subject.eml")
        );
        let attached = m.attached_text.as_deref().expect("texte joint");
        for word in [
            "Inner subject",
            "Inner Person",
            "in@x.org",
            "unique-inner-word",
            "inner.pdf",
        ] {
            assert!(attached.contains(word), "{word} absent de {attached:?}");
        }
        assert_eq!(parse_message(b"Subject: x\n\nb\n").attached_text, None);
    }

    #[test]
    fn single_part_binary_message_is_an_attachment() {
        let raw = b"Subject: scan\nContent-Type: application/pdf; name=scan.pdf\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n";
        let m = parse_message(raw);
        assert_eq!(m.text_body, None);
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].filename.as_deref(), Some("scan.pdf"));
        assert_eq!(attachment_bytes(raw, 0).expect("pdf").1, b"%PDF-1.4\n");
    }

    // ---------------------------------------------------------------- messages dégradés

    #[test]
    fn empty_messages_are_degraded_not_panicking() {
        let m = parse_fixture("empty-message.mbox");
        assert_eq!(m[0].subject, None);
        assert!(m[0].headers.is_empty() && m[0].from.is_empty() && m[0].attachments.is_empty());
        assert_eq!(m[0].text_body, None);
        assert_eq!(m[0].date, Some(utc(2024, 11, 4, 10, 0, 0)));
        assert_eq!(m[1].subject.as_deref(), Some("Pas de corps"));
        assert_eq!(m[1].text_body, None);
        assert_eq!(
            m[2].text_body.as_deref().map(str::trim),
            Some("Corps normal.")
        );
    }

    #[test]
    fn empty_input_gives_default_message() {
        assert_eq!(parse_message(b""), ParsedMessage::default());
    }

    #[test]
    fn headerless_text_is_kept_as_body() {
        let m = parse_message(b"juste du texte sans en-tete");
        assert_eq!(m.subject, None);
        assert!(m.headers.is_empty());
        assert_eq!(m.text_body.as_deref(), Some("juste du texte sans en-tete"));
    }

    #[test]
    fn body_without_blank_line_after_headers_is_kept() {
        let m = parse_message(
            b"Subject: nb1\nFrom: a@x\nHello there, important searchable words\nSecond line\n\nThird paragraph\n",
        );
        assert_eq!(m.subject.as_deref(), Some("nb1"));
        assert_eq!(m.from[0].address.as_deref(), Some("a@x"));
        assert_eq!(
            m.text_body.as_deref(),
            Some("Hello there, important searchable words\nSecond line\n\nThird paragraph\n")
        );
        let crlf = parse_message(b"Subject: c\r\nX-A: 1\r\n  suite\r\nCorps direct\r\n");
        assert_eq!(header(&crlf, "X-A"), Some("1 suite"));
        assert_eq!(crlf.text_body.as_deref(), Some("Corps direct\n"));
    }

    #[test]
    fn multipart_boundary_right_after_headers_is_parsed() {
        let m = parse_message(
            b"Subject: nb2\nContent-Type: multipart/mixed; boundary=x\n--x\nContent-Type: text/plain\n\npart text\n--x--\n",
        );
        assert_eq!(m.text_body.as_deref().map(str::trim), Some("part text"));
        assert_eq!(
            header(&m, "Content-Type"),
            Some("multipart/mixed; boundary=x")
        );
        assert_eq!(m.headers.len(), 2);
        let raw = b"Subject: a\nContent-Type: multipart/mixed; boundary=x\n--x\nContent-Type: text/plain\n\nt\n\
                    --x\nContent-Type: application/pdf; name=a.pdf\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQK\n--x--\n";
        let m = parse_message(raw);
        assert_eq!(m.attachments.len(), 1);
        let (attachment, bytes) = attachment_bytes(raw, 0).expect("pièce jointe");
        assert_eq!(attachment, m.attachments[0]);
        assert_eq!(bytes, b"%PDF-1.4\n");
    }

    #[test]
    fn headerless_message_after_envelope_keeps_its_text() {
        let m = parse_message(b"From a@x Mon Jan  1 10:00:00 2024\nHello body no header\nline2\n");
        assert!(m.headers.is_empty());
        assert_eq!(
            m.text_body.as_deref(),
            Some("Hello body no header\nline2\n")
        );
        assert_eq!(m.date, Some(utc(2024, 1, 1, 10, 0, 0)));
    }

    #[test]
    fn obsolete_and_non_ascii_header_names_stay_headers() {
        let m = parse_message("Subject : obs\nX-Été: v\nFrom: a@x\n\nb\n".as_bytes());
        assert_eq!(m.subject.as_deref(), Some("obs"));
        assert_eq!(m.from[0].address.as_deref(), Some("a@x"));
        assert_eq!(m.text_body.as_deref(), Some("b\n"));
    }

    #[test]
    fn headerless_text_is_bounded() {
        let raw = vec![b'z'; MAX_DEGRADED_TEXT + 10];
        let m = parse_message(&raw);
        assert_eq!(m.text_body.map(|t| t.len()), Some(MAX_DEGRADED_TEXT));
        assert_eq!(m.size, raw.len() as u64);
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut state = 0xDEAD_BEEF_CAFE_F00Du64;
        let alphabet: &[u8] =
            b"From: \r\n\t;=?<>@\"-Content-Type multipart/mixed boundary=b --b base64 \xff\xc3";
        for round in 0..2_000usize {
            let len = (xorshift(&mut state) % 600) as usize;
            let mut raw = Vec::with_capacity(len);
            for _ in 0..len {
                let r = xorshift(&mut state);
                raw.push(if round % 2 == 0 {
                    r as u8
                } else {
                    alphabet[(r % alphabet.len() as u64) as usize]
                });
            }
            let parsed = parse_message(&raw);
            assert_eq!(parsed.size, raw.len() as u64);
            for i in 0..parsed.attachments.len().min(3) {
                let _ = attachment_bytes(&raw, i);
            }
        }
    }

    #[test]
    fn truncated_messages_never_panic() {
        for name in [
            "multipart-nested.mbox",
            "attachments.mbox",
            "rfc2047-subjects.mbox",
            "crlf.mbox",
            "gmail-labels.mbox",
        ] {
            let data = fixture_bytes(name);
            let step = (data.len() / 400).max(1);
            for cut in (0..=data.len()).step_by(step) {
                let prefix = &data[..cut];
                for (o, l) in split_mbox_bytes(prefix) {
                    let raw = &prefix[o as usize..(o + l) as usize];
                    let parsed = parse_message(raw);
                    for (i, expected) in parsed.attachments.iter().enumerate() {
                        let (attachment, _) =
                            attachment_bytes(raw, i).expect("pièce jointe listée");
                        assert_eq!(&attachment, expected);
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- échantillon Gmail

    #[test]
    fn takeout_sample_is_fully_parsed() {
        let messages = parse_fixture("gmail-takeout-sample.mbox");
        assert_eq!(messages.len(), 30);
        for (i, m) in messages.iter().enumerate() {
            assert!(m.message_id.is_some(), "#{i} message_id");
            assert!(m.date.is_some(), "#{i} date");
            assert!(m.subject.is_some(), "#{i} subject");
            assert!(m.gmail_thread_id.is_some(), "#{i} thread");
            assert!(!m.labels.is_empty(), "#{i} labels");
            assert!(
                m.text_body.as_deref().is_some_and(|t| !t.trim().is_empty()),
                "#{i} text_body"
            );
            assert_eq!(m.from.len(), 1, "#{i} from");
        }
        let with_attachments = messages
            .iter()
            .filter(|m| !m.attachments.is_empty())
            .count();
        assert_eq!(with_attachments, 5);
        let total_attachments: usize = messages.iter().map(|m| m.attachments.len()).sum();
        assert_eq!(total_attachments, 6);
        let with_html = messages.iter().filter(|m| m.html_body.is_some()).count();
        assert_eq!(with_html, 10);
    }

    /// Les totaux documentés dans tests/fixtures/README.md.
    #[test]
    fn takeout_sample_documented_totals() {
        use std::collections::{BTreeMap, BTreeSet};
        let m = parse_fixture("gmail-takeout-sample.mbox");
        let mut labels: BTreeMap<&str, usize> = BTreeMap::new();
        let mut senders: BTreeMap<&str, usize> = BTreeMap::new();
        for msg in &m {
            for label in &msg.labels {
                *labels.entry(label).or_default() += 1;
            }
            *senders
                .entry(msg.from[0].name.as_deref().expect("nom"))
                .or_default() += 1;
            assert!(msg.attachments.iter().all(|a| !a.is_inline));
        }
        let expected_labels = [
            ("Inbox", 13),
            ("Catégorie: Promotions", 6),
            ("Newsletters", 5),
            ("Projets/Atlas", 4),
            ("Envoyés", 4),
            ("GitHub", 4),
            ("Important", 3),
            ("Work", 3),
            ("Catégorie: Réseaux sociaux", 3),
            ("Achats", 3),
            ("Famille", 2),
            ("Spam", 1),
            ("Brouillons", 1),
            ("Archivés", 1),
        ];
        assert_eq!(
            labels,
            expected_labels.into_iter().collect::<BTreeMap<_, _>>()
        );
        let expected_senders = [
            ("Sam Owner", 5),
            ("Le Monde Tech", 5),
            ("GitHub", 4),
            ("Réseau Social", 3),
            ("Boutique en ligne", 3),
            ("Alice Martin", 2),
            ("Bob Dupont", 2),
            ("David Smith", 2),
            ("Emma García", 2),
            ("Claire Lefèvre", 1),
            ("Winner Dept", 1),
        ];
        assert_eq!(
            senders,
            expected_senders.into_iter().collect::<BTreeMap<_, _>>()
        );
        let threads: BTreeSet<_> = m
            .iter()
            .filter_map(|x| x.gmail_thread_id.as_deref())
            .collect();
        assert_eq!(threads.len(), 19);
        assert!(
            m[17..=20]
                .iter()
                .all(|x| x.gmail_thread_id == m[17].gmail_thread_id)
        );
        assert!(
            m.windows(2).all(|w| w[0].date < w[1].date),
            "dates croissantes"
        );
        let bodies: String = m.iter().filter_map(|x| x.text_body.as_deref()).collect();
        for word in [
            "réunion",
            "Paella",
            "Biarritz",
            "Revenue",
            "FR123456789",
            "casque",
        ] {
            assert!(bodies.contains(word), "{word}");
        }
    }

    #[test]
    fn takeout_sample_threads_and_headers() {
        let m = parse_fixture("gmail-takeout-sample.mbox");
        assert_eq!(m[0].subject.as_deref(), Some("Réunion projet Atlas"));
        assert_eq!(
            m[0].from[0].address.as_deref(),
            Some("alice.martin@example.fr")
        );
        assert_eq!(m[0].cc[0].name.as_deref(), Some("Bob Dupont"));
        assert_eq!(m[0].labels, vec!["Inbox", "Important", "Projets/Atlas"]);
        assert_eq!(m[0].date, Some(utc(2024, 1, 8, 9, 15, 0)));
        assert_eq!(m[2].in_reply_to.as_deref(), Some("atlas-2@example.net"));
        assert_eq!(
            m[2].references,
            vec!["atlas-1@example.fr", "atlas-2@example.net"]
        );
        assert!(
            m[2].text_body
                .as_deref()
                .is_some_and(|t| t.contains("\nFrom my side the budget is ready."))
        );
        assert_eq!(
            m[2].attachments[0].filename.as_deref(),
            Some("budget-atlas-2024.pdf")
        );
        assert_eq!(m[0].gmail_thread_id, m[3].gmail_thread_id);
        let claire = m
            .iter()
            .find(|x| x.subject.as_deref() == Some("Photos des vacances"))
            .expect("photos");
        assert_eq!(claire.from[0].name.as_deref(), Some("Claire Lefèvre"));
        assert_eq!(claire.attachments.len(), 2);
        assert_eq!(claire.attachments[0].mime_type, "image/jpeg");
    }

    #[test]
    fn thunderbird_expunged_flag_is_detected_in_headers_only() {
        let msg = |headers: &str| format!("From - Mon Jan 01 00:00:00 2024\n{headers}\nSubject: s\n\ncorps\n");
        assert!(is_expunged(msg("X-Mozilla-Status: 0009").as_bytes()));
        assert!(is_expunged(msg("x-mozilla-status :  0008\r").as_bytes()));
        assert!(is_expunged(b"X-Mozilla-Status: 8\n\nsans enveloppe\n"));
        assert!(!is_expunged(msg("X-Mozilla-Status: 0001").as_bytes()));
        assert!(!is_expunged(msg("X-Mozilla-Status2: 00800008").as_bytes()));
        assert!(!is_expunged(msg("X-Mozilla-Status: zz08").as_bytes()));
        assert!(!is_expunged(msg("X-Mozilla-Status:").as_bytes()));
        assert!(!is_expunged(msg("X-Mozilla-Status: 123456789").as_bytes()));
        assert!(!is_expunged(msg("From: a@b").as_bytes()));
        // Dans le corps : ignoré.
        assert!(!is_expunged(
            b"From - Mon Jan 01 00:00:00 2024\nSubject: s\n\nX-Mozilla-Status: 0008\n"
        ));
        assert!(!is_expunged(b""));
        assert!(!is_expunged(&[0xff; 64]));
    }
}
