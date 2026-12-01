//! Découpage d'un fichier mbox en messages bruts, en streaming (mmap + memchr).
//!
//! Sémantique du découpage (contrat) :
//! - Un message commence à une ligne d'enveloppe `From ` (début de fichier ou précédée d'une
//!   ligne vide) dont le reste ressemble à `<expéditeur> <date asctime>` ; une ligne `From `
//!   qui ne satisfait pas ce critère (ex. « From here on, … » dans un corps) ne découpe PAS.
//! - `offset` = position du premier octet de la ligne d'enveloppe ; `length` = nombre
//!   d'octets jusqu'à la ligne d'enveloppe suivante (exclue) ou la fin du fichier.
//! - `bytes` = exactement `file[offset..offset+length]`, ligne d'enveloppe incluse, aucun
//!   dé-échappement (`>From` reste tel quel — c'est `parse_message` qui dé-échappe).
//! - Fins de ligne LF ou CRLF acceptées. Fichier vide → aucun message. Octets avant la
//!   première enveloppe (ex. BOM, en-têtes de dossier) → ignorés.
//! - Ne panique jamais sur un contenu arbitraire.
//!
//! Précision d'implémentation : la *première* enveloppe du fichier n'exige pas de ligne vide
//! devant elle (elle peut suivre un BOM UTF-8 ou du texte parasite en début de fichier) ;
//! toutes les suivantes l'exigent.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use memchr::memmem;
use memmap2::Mmap;

use super::envelope::{MAX_ENVELOPE_LINE, is_envelope_rest};
use crate::error::{AppError, Result};

const ENVELOPE_PREFIX: &[u8] = b"From ";
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Message brut tel que découpé dans le fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMessage {
    /// Numéro séquentiel (0-based) dans le fichier.
    pub index: u64,
    /// Position du premier octet de la ligne d'enveloppe `From `.
    pub offset: u64,
    /// Longueur en octets du message (enveloppe incluse).
    pub length: u64,
    /// Contenu de la ligne d'enveloppe après `From ` (sans fin de ligne), si présente.
    pub from_line: Option<String>,
    /// Octets bruts du message (`file[offset..offset+length]`).
    pub bytes: Vec<u8>,
}

/// Itérateur en streaming sur les messages d'un fichier mbox.
pub struct MboxSplitter {
    /// `None` pour un fichier vide (un mmap de longueur nulle n'est pas portable).
    map: Option<Mmap>,
    /// Début du prochain message à émettre ; `None` une fois le fichier épuisé.
    cursor: Option<usize>,
    started: bool,
    next_index: u64,
    bytes_read: u64,
}

impl MboxSplitter {
    /// Ouvre le fichier (mmap en lecture seule). Erreur si le fichier n'existe pas.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let map = if len == 0 {
            None
        } else {
            // SAFETY: le mapping est en lecture seule et n'est jamais exposé hors de cette
            // structure. Si un autre processus tronque le fichier pendant la lecture, l'accès
            // peut lever SIGBUS : risque inhérent au mmap, accepté (spec §3.1).
            let map = unsafe { Mmap::map(&file)? };
            #[cfg(unix)]
            {
                // Indication de lecture séquentielle : purement consultative.
                let _ = map.advise(memmap2::Advice::Sequential);
            }
            Some(map)
        };
        Ok(Self {
            map,
            cursor: None,
            started: false,
            next_index: 0,
            bytes_read: 0,
        })
    }

    /// Taille totale du fichier en octets.
    pub fn total_bytes(&self) -> u64 {
        self.map.as_ref().map_or(0, |m| m.len() as u64)
    }

    /// Octets déjà consommés (pour la progression).
    pub fn bytes_read(&self) -> u64 {
        self.bytes_read
    }

    fn data(&self) -> &[u8] {
        self.map.as_deref().unwrap_or(&[])
    }
}

impl Iterator for MboxSplitter {
    type Item = Result<RawMessage>;

    fn next(&mut self) -> Option<Self::Item> {
        if !self.started {
            self.started = true;
            self.cursor = first_envelope(self.data());
        }
        let Some(start) = self.cursor else {
            self.bytes_read = self.total_bytes();
            return None;
        };
        let data = self.data();
        let next = next_envelope_after(data, start);
        let end = next.unwrap_or(data.len());
        let Some(bytes) = data.get(start..end) else {
            // Impossible par construction (start < end <= len) ; on s'arrête proprement.
            self.cursor = None;
            return Some(Err(AppError::Parse(format!(
                "découpage mbox incohérent à l'octet {start}"
            ))));
        };
        let message = RawMessage {
            index: self.next_index,
            offset: start as u64,
            length: bytes.len() as u64,
            from_line: envelope_line(bytes),
            bytes: bytes.to_vec(),
        };
        self.cursor = next;
        self.next_index += 1;
        self.bytes_read = end as u64;
        Some(Ok(message))
    }
}

impl std::iter::FusedIterator for MboxSplitter {}

/// Découpe pure : retourne les `(offset, length)` de chaque message de `data`.
/// Même sémantique que l'itérateur ; sert aux tests et à l'implémentation.
pub fn split_mbox_bytes(data: &[u8]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut cursor = first_envelope(data);
    while let Some(start) = cursor {
        cursor = next_envelope_after(data, start);
        let end = cursor.unwrap_or(data.len());
        out.push((start as u64, end.saturating_sub(start) as u64));
    }
    out
}

/// Relit les octets bruts d'un message à partir de sa position (enveloppe incluse).
pub fn read_message_at(path: &Path, offset: u64, length: u64) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let end = offset.checked_add(length).filter(|end| *end <= file_len).ok_or_else(|| {
        AppError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            format!(
                "plage {offset}+{length} hors du fichier ({file_len} octets) : le mbox a peut-être été modifié"
            ),
        ))
    })?;
    let len = usize::try_from(end - offset)
        .map_err(|_| AppError::Other(format!("message trop volumineux ({length} octets)")))?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// Contenu de la ligne d'enveloppe (après `From `, sans `\r\n`) si `message` en commence une.
fn envelope_line(message: &[u8]) -> Option<String> {
    let rest = message.strip_prefix(ENVELOPE_PREFIX)?;
    let line = match memchr::memchr(b'\n', rest) {
        Some(eol) => rest.get(..eol)?,
        None => rest,
    };
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    Some(String::from_utf8_lossy(line).into_owned())
}

/// Position de la première enveloppe : en tête de fichier (éventuellement après un BOM), ou à
/// n'importe quel début de ligne ensuite (texte parasite toléré, sans exiger de ligne vide).
fn first_envelope(data: &[u8]) -> Option<usize> {
    if is_envelope_at(data, 0) {
        return Some(0);
    }
    if data.starts_with(UTF8_BOM) && is_envelope_at(data, UTF8_BOM.len()) {
        return Some(UTF8_BOM.len());
    }
    find_line_start_envelope(data, 1, false)
}

/// Position de l'enveloppe qui suit le message commençant en `start` (ligne vide exigée).
fn next_envelope_after(data: &[u8], start: usize) -> Option<usize> {
    find_line_start_envelope(data, start.saturating_add(1), true)
}

/// Cherche la première position `p >= from` en début de ligne où commence une enveloppe
/// valide ; si `need_blank_line`, la ligne précédente doit être vide (LF ou CRLF).
fn find_line_start_envelope(data: &[u8], from: usize, need_blank_line: bool) -> Option<usize> {
    let finder = memmem::Finder::new(b"\nFrom ");
    // Le `\n` qui précède la ligne peut se trouver juste avant `from`.
    let mut search = from.saturating_sub(1);
    loop {
        let haystack = data.get(search..)?;
        let newline = search + finder.find(haystack)?;
        let candidate = newline + 1;
        if candidate >= from
            && (!need_blank_line || line_before_is_blank(data, newline))
            && is_envelope_at(data, candidate)
        {
            return Some(candidate);
        }
        search = candidate;
    }
}

/// La ligne qui se termine par le `\n` situé en `newline` est-elle vide ?
fn line_before_is_blank(data: &[u8], newline: usize) -> bool {
    let Some(before) = data.get(..newline) else {
        return false;
    };
    let before = before.strip_suffix(b"\r").unwrap_or(before);
    before.is_empty() || before.ends_with(b"\n")
}

/// Une ligne d'enveloppe valide commence-t-elle en `pos` ?
fn is_envelope_at(data: &[u8], pos: usize) -> bool {
    let Some(rest) = data
        .get(pos..)
        .and_then(|d| d.strip_prefix(ENVELOPE_PREFIX))
    else {
        return false;
    };
    // Fenêtre bornée : une ligne plus longue que MAX_ENVELOPE_LINE n'est pas une enveloppe.
    let window = rest
        .get(..rest.len().min(MAX_ENVELOPE_LINE + 2))
        .unwrap_or(rest);
    let line = match memchr::memchr(b'\n', window) {
        Some(eol) => window.get(..eol).unwrap_or(window),
        None if window.len() == rest.len() => window,
        None => return false,
    };
    is_envelope_rest(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    const ENV_A: &str = "From alice@example.com Mon Jan  1 10:00:00 2024\n";
    const ENV_B: &str = "From bob@example.com Tue Jan  2 11:00:00 2024\n";

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn slices<'a>(data: &'a [u8], parts: &[(u64, u64)]) -> Vec<&'a [u8]> {
        parts
            .iter()
            .map(|(o, l)| &data[*o as usize..(*o + *l) as usize])
            .collect()
    }

    /// Vérifie que l'itérateur donne exactement les mêmes positions que `split_mbox_bytes`.
    fn assert_iterator_matches(data: &[u8]) -> Vec<RawMessage> {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        file.write_all(data).expect("write");
        file.flush().expect("flush");
        let messages: Vec<RawMessage> = MboxSplitter::open(file.path())
            .expect("open")
            .collect::<Result<Vec<_>>>()
            .expect("messages");
        let from_iter: Vec<(u64, u64)> = messages.iter().map(|m| (m.offset, m.length)).collect();
        assert_eq!(from_iter, split_mbox_bytes(data));
        for (i, m) in messages.iter().enumerate() {
            assert_eq!(m.index, i as u64);
            assert_eq!(
                m.bytes,
                &data[m.offset as usize..(m.offset + m.length) as usize]
            );
        }
        messages
    }

    #[test]
    fn empty_input_has_no_message() {
        assert!(split_mbox_bytes(b"").is_empty());
        assert!(assert_iterator_matches(b"").is_empty());
    }

    #[test]
    fn input_without_envelope_has_no_message() {
        assert!(split_mbox_bytes(b"Subject: hi\n\nbody\n").is_empty());
        assert!(split_mbox_bytes(b"From here on, nothing\n").is_empty());
    }

    #[test]
    fn splits_two_messages_and_covers_the_file() {
        let data = format!("{ENV_A}Subject: a\n\nbody a\n\n{ENV_B}Subject: b\n\nbody b\n");
        let parts = split_mbox_bytes(data.as_bytes());
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, 0);
        assert_eq!(parts[0].0 + parts[0].1, parts[1].0);
        assert_eq!(parts[1].0 + parts[1].1, data.len() as u64);
        let s = slices(data.as_bytes(), &parts);
        assert!(s[1].starts_with(b"From bob@example.com"));
        assert_iterator_matches(data.as_bytes());
    }

    #[test]
    fn from_line_in_body_without_blank_line_does_not_split() {
        let data = format!(
            "{ENV_A}Subject: a\n\nline one\nFrom bob@example.com Tue Jan  2 11:00:00 2024\nline three\n"
        );
        assert_eq!(split_mbox_bytes(data.as_bytes()).len(), 1);
    }

    #[test]
    fn non_envelope_from_line_after_blank_line_does_not_split() {
        let data =
            format!("{ENV_A}Subject: a\n\nIntro\n\nFrom here on, we do things differently.\n");
        assert_eq!(split_mbox_bytes(data.as_bytes()).len(), 1);
    }

    #[test]
    fn escaped_from_is_not_a_boundary_and_bytes_are_untouched() {
        let data =
            format!("{ENV_A}Subject: a\n\n>From alice@example.com Mon Jan  1 10:00:00 2024\n");
        let parts = split_mbox_bytes(data.as_bytes());
        assert_eq!(parts, vec![(0, data.len() as u64)]);
        let messages = assert_iterator_matches(data.as_bytes());
        assert!(messages[0].bytes.windows(6).any(|w| w == b">From "));
    }

    #[test]
    fn crlf_line_endings_are_supported() {
        let data = "From a@x Mon Jan  1 10:00:00 2024\r\nSubject: a\r\n\r\nbody\r\n\r\n\
                    From b@x Tue Jan  2 11:00:00 2024\r\nSubject: b\r\n\r\nbody\r\n";
        let messages = assert_iterator_matches(data.as_bytes());
        assert_eq!(messages.len(), 2);
        assert_eq!(
            messages[0].from_line.as_deref(),
            Some("a@x Mon Jan  1 10:00:00 2024")
        );
        assert_eq!(
            messages[1].from_line.as_deref(),
            Some("b@x Tue Jan  2 11:00:00 2024")
        );
    }

    #[test]
    fn leading_bom_and_garbage_are_skipped() {
        let mut data = UTF8_BOM.to_vec();
        data.extend_from_slice(ENV_A.as_bytes());
        data.extend_from_slice(b"Subject: a\n\nx\n");
        assert_eq!(split_mbox_bytes(&data), vec![(3, data.len() as u64 - 3)]);

        let data = format!("garbage line\nanother one\n{ENV_A}Subject: a\n\nx\n");
        let parts = split_mbox_bytes(data.as_bytes());
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0, "garbage line\nanother one\n".len() as u64);
        assert_iterator_matches(data.as_bytes());
    }

    #[test]
    fn last_message_without_trailing_newline() {
        let data = format!("{ENV_A}Subject: a\n\nx\n\n{ENV_B}Subject: b\n\nno newline at end");
        let parts = split_mbox_bytes(data.as_bytes());
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].0 + parts[1].1, data.len() as u64);
    }

    #[test]
    fn file_that_is_only_an_envelope_line() {
        let data = b"From a@x Mon Jan  1 10:00:00 2024";
        let messages = assert_iterator_matches(data);
        assert_eq!(messages.len(), 1);
        assert_eq!(
            messages[0].from_line.as_deref(),
            Some("a@x Mon Jan  1 10:00:00 2024")
        );
    }

    #[test]
    fn consecutive_envelopes_separated_by_blank_line_give_empty_messages() {
        let data = format!("{ENV_A}\n{ENV_B}\n");
        let messages = assert_iterator_matches(data.as_bytes());
        assert_eq!(messages.len(), 2);
    }

    #[test]
    fn huge_line_is_handled() {
        let mut data = format!("{ENV_A}Subject: a\n\n").into_bytes();
        data.extend(std::iter::repeat_n(b'x', 2 * 1024 * 1024));
        data.extend_from_slice(format!("\n\n{ENV_B}Subject: b\n\nb\n").as_bytes());
        assert_eq!(assert_iterator_matches(&data).len(), 2);
    }

    #[test]
    fn huge_from_line_is_not_an_envelope() {
        let mut data = format!("{ENV_A}Subject: a\n\nx\n\nFrom ").into_bytes();
        data.extend(std::iter::repeat_n(b'y', 10_000));
        data.extend_from_slice(b" Mon Jan  1 10:00:00 2024\n");
        assert_eq!(split_mbox_bytes(&data).len(), 1);
    }

    #[test]
    fn bytes_read_progresses_to_total() {
        let data = format!("junk\n{ENV_A}a\n\n{ENV_B}b\n");
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        file.write_all(data.as_bytes()).expect("write");
        let mut splitter = MboxSplitter::open(file.path()).expect("open");
        assert_eq!(splitter.total_bytes(), data.len() as u64);
        assert_eq!(splitter.bytes_read(), 0);
        let first = splitter.next().expect("1").expect("ok");
        assert_eq!(splitter.bytes_read(), first.offset + first.length);
        let _ = splitter.next().expect("2").expect("ok");
        assert_eq!(splitter.bytes_read(), data.len() as u64);
        assert!(splitter.next().is_none());
        assert!(splitter.next().is_none());
        assert_eq!(splitter.bytes_read(), splitter.total_bytes());
    }

    #[test]
    fn open_missing_file_is_an_io_error() {
        let err = MboxSplitter::open(Path::new("/definitely/not/here.mbox"))
            .err()
            .expect("erreur");
        assert_eq!(err.kind(), "io");
    }

    #[test]
    fn read_message_at_roundtrip_and_out_of_range() {
        let data = format!("{ENV_A}Subject: a\n\nx\n\n{ENV_B}Subject: b\n\ny\n");
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        file.write_all(data.as_bytes()).expect("write");
        for (offset, length) in split_mbox_bytes(data.as_bytes()) {
            let bytes = read_message_at(file.path(), offset, length).expect("lecture");
            assert_eq!(
                bytes,
                &data.as_bytes()[offset as usize..(offset + length) as usize]
            );
        }
        let len = data.len() as u64;
        assert_eq!(
            read_message_at(file.path(), len, 0).expect("vide"),
            Vec::<u8>::new()
        );
        assert_eq!(
            read_message_at(file.path(), len - 1, 2)
                .expect_err("hors fichier")
                .kind(),
            "io"
        );
        assert_eq!(
            read_message_at(file.path(), u64::MAX, 2)
                .expect_err("débordement")
                .kind(),
            "io"
        );
        assert_eq!(
            read_message_at(Path::new("/nope/x.mbox"), 0, 1)
                .expect_err("absent")
                .kind(),
            "io"
        );
    }

    #[test]
    fn random_bytes_never_panic_and_partition_the_tail() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let alphabet: &[u8] = b"From \n\r>:0123456789 MonJan2024@x\xff\x00";
        for round in 0..300 {
            let len = (round * 37) % 2_000;
            let mut data = Vec::with_capacity(len + ENV_A.len());
            if round % 2 == 0 {
                data.extend_from_slice(ENV_A.as_bytes());
            }
            for _ in 0..len {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                data.push(alphabet[(state % alphabet.len() as u64) as usize]);
            }
            if round % 3 == 0 {
                data.extend_from_slice(format!("\n\n{ENV_B}x").as_bytes());
            }
            let parts = split_mbox_bytes(&data);
            // Les messages sont contigus et finissent en fin de fichier.
            for pair in parts.windows(2) {
                assert_eq!(pair[0].0 + pair[0].1, pair[1].0);
            }
            if let Some(last) = parts.last() {
                assert_eq!(last.0 + last.1, data.len() as u64);
            }
            for (o, _) in &parts {
                assert!(data[*o as usize..].starts_with(b"From "));
            }
        }
    }

    #[test]
    fn fixtures_iterator_and_pure_split_agree() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).expect("fixtures") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("mbox") {
                continue;
            }
            let data = std::fs::read(&path).expect("read");
            let pure = split_mbox_bytes(&data);
            let iter: Vec<(u64, u64)> = MboxSplitter::open(&path)
                .expect("open")
                .map(|m| m.map(|m| (m.offset, m.length)))
                .collect::<Result<_>>()
                .expect("ok");
            assert_eq!(pure, iter, "{}", path.display());
            checked += 1;
        }
        assert!(checked >= 15, "fixtures manquantes ({checked})");
    }

    /// Nombre de messages attendu pour chaque fixture.
    #[test]
    fn fixture_message_counts() {
        let expected = [
            ("empty-file.mbox", 0),
            ("mboxrd-escaped-from.mbox", 2),
            ("from-in-body.mbox", 2),
            ("crlf.mbox", 3),
            ("multipart-nested.mbox", 1),
            ("rfc2047-subjects.mbox", 3),
            ("legacy-charsets.mbox", 2),
            ("attachments.mbox", 2),
            ("dates.mbox", 3),
            ("duplicate-message-id.mbox", 2),
            ("gmail-labels.mbox", 2),
            ("empty-message.mbox", 3),
            ("non-utf8.mbox", 1),
            ("long-line.mbox", 2),
            ("leading-garbage.mbox", 2),
            ("bom.mbox", 1),
            ("no-final-newline.mbox", 2),
            ("envelope-variants.mbox", 4),
            ("gmail-takeout-sample.mbox", 30),
        ];
        for (name, count) in expected {
            let data = std::fs::read(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(split_mbox_bytes(&data).len(), count, "{name}");
        }
    }

    #[test]
    fn from_in_body_fixture_keeps_body_lines() {
        let data = std::fs::read(fixture("from-in-body.mbox")).expect("read");
        let parts = split_mbox_bytes(&data);
        let first = slices(&data, &parts)[0];
        let text = String::from_utf8_lossy(first);
        assert!(text.contains("\nFrom the archives of"), "{text}");
        assert!(
            text.contains("\nFrom jane@example.org Wed Mar  6 09:00:00 2024\n"),
            "{text}"
        );
    }
}
