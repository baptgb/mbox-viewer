//! Reconnaissance et analyse des lignes d'enveloppe mbox (`From <expéditeur> <date asctime>`).
//!
//! Variantes acceptées (non exhaustif) :
//! - `From user@example.com Sat Jan  3 01:05:34 1996` (classique, jour sur deux espaces) ;
//! - `From 1234567890123456789@xxx Mon Jan 01 00:00:00 +0000 2024` (Gmail Takeout) ;
//! - `From - Mon Jan 01 00:00:00 2024` (Thunderbird) ;
//! - `From MAILER-DAEMON Fri Jul  8 12:08:34 2011` ;
//! - fuseau numérique (`+0200`, `+05:30`) ou alphabétique (`UTC`, `GMT+01:00`) avant/après
//!   l'année, commentaire final (`(PDT)`), jour de semaine absent, noms de jour et de mois
//!   complets, heure sans secondes, expéditeur vide ;
//! - expéditeur entre guillemets contenant des espaces (`"Jean Pierre de la Fontaine"`, DN
//!   Exchange cité par readpst), de longueur quelconque (bornée par `MAX_ENVELOPE_LINE`) ;
//! - date au format RFC 2822 (`Mon, 01 Jan 2024 00:00:00 +0000`).
//!
//! Tout est borné : aucune allocation, aucune panique sur une entrée arbitraire.

use chrono::NaiveDate;

/// Longueur maximale (octets) d'une ligne d'enveloppe examinée. Au-delà, la ligne n'est
/// pas considérée comme une enveloppe (évite de valider des lignes géantes de corps).
pub(crate) const MAX_ENVELOPE_LINE: usize = 1024;

/// Nombre maximal de jetons que peut occuper un expéditeur **non cité** (au-delà, la ligne
/// ressemble davantage à une phrase de corps qu'à une enveloppe).
const MAX_SENDER_TOKENS: usize = 3;

/// Nombre maximal de jetons à analyser après l'expéditeur.
const MAX_TOKENS: usize = 12;

/// Date d'enveloppe décomposée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AscTime {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    /// Décalage du fuseau en secondes (est de UTC positif).
    offset_secs: i64,
}

impl AscTime {
    fn to_unix(self) -> Option<i64> {
        let date = NaiveDate::from_ymd_opt(self.year, self.month, self.day)?;
        let naive = date.and_hms_opt(self.hour, self.minute, self.second)?;
        Some(naive.and_utc().timestamp() - self.offset_secs)
    }
}

/// Indique si `rest` (contenu de la ligne après `From `, sans fin de ligne) ressemble à une
/// enveloppe mbox : `<expéditeur> <date asctime>`.
pub(crate) fn is_envelope_rest(rest: &[u8]) -> bool {
    parse_envelope_rest(rest).is_some()
}

/// Date Unix UTC portée par une ligne d'enveloppe. Accepte la ligne avec ou sans le préfixe
/// `From ` (le contenu de [`crate::mbox::RawMessage::from_line`] convient directement).
pub fn envelope_date(from_line: &str) -> Option<i64> {
    let bytes = from_line.as_bytes();
    envelope_timestamp(bytes.strip_prefix(b"From ").unwrap_or(bytes))
}

/// Variante octets de [`envelope_date`] : `rest` = contenu de la ligne après `From `.
pub(crate) fn envelope_timestamp(rest: &[u8]) -> Option<i64> {
    parse_envelope_rest(rest)?.to_unix()
}

fn parse_envelope_rest(rest: &[u8]) -> Option<AscTime> {
    if rest.len() > MAX_ENVELOPE_LINE {
        return None;
    }
    let rest_len = rest.iter().rposition(|b| *b != b'\r').map_or(0, |i| i + 1);
    let rest = rest.get(..rest_len).unwrap_or_default();
    // Expéditeur cité (`"Jean Pierre" …`, DN Exchange) : il s'étend jusqu'au guillemet fermant,
    // espaces compris ; la date suit immédiatement.
    let trimmed = rest.trim_ascii_start();
    if let Some(quoted) = trimmed.strip_prefix(b"\"")
        && let Some(close) = memchr::memchr(b'"', quoted)
        && let Some(after) = quoted.get(close + 1..)
        && after.first().is_some_and(|b| *b == b' ' || *b == b'\t')
    {
        let mut tokens: [&[u8]; MAX_TOKENS] = [&[]; MAX_TOKENS];
        let tokens = tokenize(after, &mut tokens)?;
        return parse_date_tokens(tokens);
    }
    let mut tokens: [&[u8]; MAX_TOKENS] = [&[]; MAX_TOKENS];
    let tokens = tokenize(rest, &mut tokens)?;
    // L'expéditeur occupe 0 à MAX_SENDER_TOKENS jetons ; la date suit immédiatement.
    (0..=MAX_SENDER_TOKENS.min(tokens.len()))
        .find_map(|start| parse_date_tokens(tokens.get(start..)?))
}

/// Découpe `line` en jetons (espaces/tabulations) dans `slots` ; `None` s'il y en a trop.
fn tokenize<'a, 'b>(
    line: &'a [u8],
    slots: &'b mut [&'a [u8]; MAX_TOKENS],
) -> Option<&'b [&'a [u8]]> {
    let mut count = 0usize;
    for token in line
        .split(|b| *b == b' ' || *b == b'\t')
        .filter(|t| !t.is_empty())
    {
        *slots.get_mut(count)? = token;
        count += 1;
    }
    slots.get(..count)
}

/// Date d'enveloppe (asctime ou RFC 2822), commentaire final `(…)` toléré.
fn parse_date_tokens(tokens: &[&[u8]]) -> Option<AscTime> {
    let tokens = strip_trailing_comment(tokens)?;
    parse_asctime(tokens).or_else(|| parse_rfc2822(tokens))
}

/// Retire un commentaire final entre parenthèses (`(PDT)`, `(heure de Paris)`).
fn strip_trailing_comment<'a, 'b>(tokens: &'b [&'a [u8]]) -> Option<&'b [&'a [u8]]> {
    if !tokens.last().is_some_and(|t| t.ends_with(b")")) {
        return Some(tokens);
    }
    let open = tokens.iter().rposition(|t| t.starts_with(b"("))?;
    tokens.get(..open)
}

/// Analyse `[jour-semaine] mois jour hh:mm[:ss] [fuseau] année [fuseau]`, jetons exacts.
fn parse_asctime(tokens: &[&[u8]]) -> Option<AscTime> {
    let mut idx = 0usize;
    if tokens.first().is_some_and(|t| is_weekday(t)) {
        idx += 1;
    }
    let month = month_number(tokens.get(idx)?)?;
    let day = parse_number(tokens.get(idx + 1)?, 1, 2).filter(|d| (1..=31).contains(d))?;
    let (hour, minute, second) = parse_time(tokens.get(idx + 2)?)?;
    let (year, offset_secs) = parse_year_and_zone(tokens.get(idx + 3..)?)?;
    Some(AscTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        offset_secs,
    })
}

/// Analyse `[jour-semaine,] jour mois année hh:mm[:ss] [fuseau]` (RFC 2822).
fn parse_rfc2822(tokens: &[&[u8]]) -> Option<AscTime> {
    let mut idx = 0usize;
    if tokens.first().is_some_and(|t| is_weekday(t)) {
        idx += 1;
    }
    let day = parse_number(tokens.get(idx)?, 1, 2).filter(|d| (1..=31).contains(d))?;
    let month = month_number(tokens.get(idx + 1)?)?;
    let year_token = tokens.get(idx + 2)?;
    let (hour, minute, second) = parse_time(tokens.get(idx + 3)?)?;
    let mut tail: [&[u8]; MAX_TOKENS] = [&[]; MAX_TOKENS];
    *tail.first_mut()? = year_token;
    let zone = tokens.get(idx + 4..)?;
    if zone.len() > 1 {
        return None;
    }
    for (slot, token) in tail.iter_mut().skip(1).zip(zone) {
        *slot = token;
    }
    let (year, offset_secs) = parse_year_and_zone(tail.get(..1 + zone.len())?)?;
    Some(AscTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        offset_secs,
    })
}

/// Fin de date : l'année (4 chiffres) et au plus deux fuseaux, dans n'importe quel ordre.
fn parse_year_and_zone(tail: &[&[u8]]) -> Option<(i32, i64)> {
    if tail.is_empty() || tail.len() > 3 {
        return None;
    }
    let mut year = None;
    let mut offset_secs = 0i64;
    for token in tail {
        if year.is_none()
            && let Some(y) = parse_number(token, 4, 4)
        {
            year = Some(y);
            continue;
        }
        match parse_zone(token) {
            Some(Some(offset)) => offset_secs = offset,
            Some(None) => {}
            None => return None,
        }
    }
    let year = year.filter(|y| (1900..=2999).contains(y))?;
    Some((i32::try_from(year).ok()?, offset_secs))
}

/// Jour de la semaine en anglais, abrégé ou complet, virgule finale tolérée.
fn is_weekday(token: &[u8]) -> bool {
    const DAYS: [&[u8]; 7] = [
        b"monday",
        b"tuesday",
        b"wednesday",
        b"thursday",
        b"friday",
        b"saturday",
        b"sunday",
    ];
    let token = token.strip_suffix(b",").unwrap_or(token);
    DAYS.iter().any(|d| matches_name(d, token))
}

/// Mois en anglais, abrégé (3 lettres) ou complet.
fn month_number(token: &[u8]) -> Option<u32> {
    const MONTHS: [&[u8]; 12] = [
        b"january",
        b"february",
        b"march",
        b"april",
        b"may",
        b"june",
        b"july",
        b"august",
        b"september",
        b"october",
        b"november",
        b"december",
    ];
    let pos = MONTHS.iter().position(|m| matches_name(m, token))?;
    u32::try_from(pos + 1).ok()
}

/// `token` = les 3 premières lettres de `full`, ou `full` entier (insensible à la casse).
fn matches_name(full: &[u8], token: &[u8]) -> bool {
    (token.len() == 3 || token.len() == full.len())
        && full
            .get(..token.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(token))
}

/// Nombre décimal de `min_len` à `max_len` chiffres ASCII.
fn parse_number(token: &[u8], min_len: usize, max_len: usize) -> Option<u32> {
    if token.len() < min_len || token.len() > max_len || !token.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        token
            .iter()
            .fold(0u32, |acc, d| acc * 10 + u32::from(d - b'0')),
    )
}

fn parse_time(token: &[u8]) -> Option<(u32, u32, u32)> {
    let mut parts = token.split(|b| *b == b':');
    let hour = parse_number(parts.next()?, 1, 2).filter(|h| *h <= 23)?;
    let minute = parse_number(parts.next()?, 2, 2).filter(|m| *m <= 59)?;
    let second = match parts.next() {
        // 60 : seconde intercalaire, ramenée à 59.
        Some(s) => parse_number(s, 2, 2).filter(|s| *s <= 60)?.min(59),
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((hour, minute, second))
}

/// Fuseau : `+hhmm`/`-hhmm`/`+hh:mm`, éventuellement précédé de `GMT`/`UTC`
/// (`GMT+01:00`) → `Some(Some(décalage))` ; abréviation alphabétique seule (`UTC`, `CEST`)
/// → `Some(None)` (ignorée, on suppose UTC) ; autre chose → `None` (pas une enveloppe).
fn parse_zone(token: &[u8]) -> Option<Option<i64>> {
    if (1..=5).contains(&token.len()) && token.iter().all(u8::is_ascii_alphabetic) {
        return Some(None);
    }
    let numeric = [b"gmt".as_slice(), b"utc"]
        .iter()
        .find_map(|p| {
            token
                .get(..p.len())
                .filter(|head| head.eq_ignore_ascii_case(p))
                .and_then(|_| token.get(p.len()..))
        })
        .unwrap_or(token);
    let (sign, digits) = numeric.split_first()?;
    if !matches!(sign, b'+' | b'-') {
        return None;
    }
    let (hours, minutes) = match digits {
        [h1, h2, b':', m1, m2] | [h1, h2, m1, m2] => (
            parse_number(&[*h1, *h2], 2, 2)?,
            parse_number(&[*m1, *m2], 2, 2)?,
        ),
        _ => return None,
    };
    if hours > 23 || minutes > 59 {
        return None;
    }
    let secs = i64::from(hours * 3600 + minutes * 60);
    Some(Some(if *sign == b'-' { -secs } else { secs }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, mo, d)
            .and_then(|date| date.and_hms_opt(h, mi, s))
            .map(|n| n.and_utc().timestamp())
            .expect("date valide")
    }

    #[test]
    fn classic_envelope_with_padded_day() {
        assert_eq!(
            envelope_date("ann@example.com Sat Jan  3 01:05:34 1996"),
            Some(820_631_134)
        );
    }

    #[test]
    fn gmail_takeout_envelope_with_zone_before_year() {
        assert_eq!(
            envelope_date("1234567890123456789@xxx Mon Jan 01 00:00:00 +0000 2024"),
            Some(ts(2024, 1, 1, 0, 0, 0))
        );
    }

    #[test]
    fn thunderbird_dash_sender() {
        assert_eq!(
            envelope_date("- Mon Jan 01 00:00:00 2024"),
            Some(ts(2024, 1, 1, 0, 0, 0))
        );
    }

    #[test]
    fn mailer_daemon_envelope() {
        assert_eq!(
            envelope_date("MAILER-DAEMON Fri Jul  8 12:08:34 2011"),
            Some(ts(2011, 7, 8, 12, 8, 34))
        );
    }

    #[test]
    fn accepts_from_prefix_and_trailing_cr() {
        assert_eq!(
            envelope_date("From - Mon Jan 01 00:00:00 2024\r"),
            Some(ts(2024, 1, 1, 0, 0, 0))
        );
    }

    #[test]
    fn numeric_zone_after_year_is_applied() {
        assert_eq!(
            envelope_date("bob@example.org Tue Mar  5 10:00:00 2019 +0200"),
            Some(ts(2019, 3, 5, 8, 0, 0))
        );
    }

    #[test]
    fn alphabetic_zone_and_missing_weekday_and_seconds() {
        assert_eq!(
            envelope_date("x@y Mar 5 10:00 UTC 2019"),
            Some(ts(2019, 3, 5, 10, 0, 0))
        );
    }

    #[test]
    fn empty_sender_is_accepted() {
        assert_eq!(
            envelope_date(" Mon Jan 01 00:00:00 2024"),
            Some(ts(2024, 1, 1, 0, 0, 0))
        );
    }

    #[test]
    fn quoted_sender_with_spaces_is_accepted() {
        assert_eq!(
            envelope_date("\"Jean Pierre de la Fontaine\" Mon Jan  1 10:00:00 2024"),
            Some(ts(2024, 1, 1, 10, 0, 0))
        );
        assert_eq!(
            envelope_date(
                "\"/O=EXCHANGELABS/OU=EXCHANGE ADMINISTRATIVE GROUP (FYDIBOHF23SPDLT)/CN=RECIPIENTS/CN=ABC\" Mon Jan  1 10:00:00 2024"
            ),
            Some(ts(2024, 1, 1, 10, 0, 0))
        );
        assert_eq!(
            envelope_date("\"John Smith\" Mon Jan  1 10:00:00 2024"),
            Some(ts(2024, 1, 1, 10, 0, 0))
        );
    }

    #[test]
    fn rfc2822_dates_and_zone_variants() {
        let cases = [
            (
                "a@x Mon, 01 Jan 2024 00:00:00 +0000",
                ts(2024, 1, 1, 0, 0, 0),
            ),
            ("a@x 1 Jan 2024 10:00 +0100", ts(2024, 1, 1, 9, 0, 0)),
            (
                "a@x Mon Jan  1 10:00:00 2024 +05:30",
                ts(2024, 1, 1, 4, 30, 0),
            ),
            (
                "a@x Mon Jan  1 10:00:00 GMT+01:00 2024",
                ts(2024, 1, 1, 9, 0, 0),
            ),
            (
                "a@x Mon Jan  1 10:00:00 2024 -0700 (PDT)",
                ts(2024, 1, 1, 17, 0, 0),
            ),
            (
                "a@x Mon Jan  1 10:00:00 2024 (heure de Paris)",
                ts(2024, 1, 1, 10, 0, 0),
            ),
            (
                "a@x Monday January  1 10:00:00 2024",
                ts(2024, 1, 1, 10, 0, 0),
            ),
        ];
        for (line, expected) in cases {
            assert_eq!(envelope_date(line), Some(expected), "{line}");
        }
    }

    #[test]
    fn body_lines_are_rejected() {
        for line in [
            "here on, everything is different.",
            "the desk of the president",
            "Mon Jan 01 2024",
            "a b c d e Mon Jan 01 00:00:00 2024",
            "x@y Mon Foo 01 00:00:00 2024",
            "x@y Mon Jan 32 00:00:00 2024",
            "x@y Mon Jan 01 24:00:00 2024",
            "x@y Mon Jan 01 00:00:00 1800",
            "x@y Mon Jan 01 00:00:00 2024 and some more words here",
            "\"a b c d e\" words then Mon Jan 01 00:00:00 2024",
            "x@y Mon Jan 01 00:00:00 2024 (unclosed",
            "x@y Mon Jan 01 00:00:00 2024 +5:30",
            "x@y Mon Janu 01 00:00:00 2024",
            "x@y Mon, 01 Jan 2024 00:00:00 +0000 extra",
            "",
        ] {
            assert!(
                !is_envelope_rest(line.as_bytes()),
                "ligne acceptée à tort : {line:?}"
            );
            assert_eq!(envelope_date(line), None);
        }
    }

    #[test]
    fn rejects_oversized_line() {
        let mut line = "x@y Mon Jan 01 00:00:00 2024".to_owned();
        line.push_str(&" ".repeat(MAX_ENVELOPE_LINE));
        assert!(!is_envelope_rest(line.as_bytes()));
    }

    #[test]
    fn invalid_calendar_date_is_envelope_without_timestamp() {
        // 31 février : structure d'enveloppe valide, date non représentable.
        assert!(is_envelope_rest(b"x@y Mon Feb 31 00:00:00 2024"));
        assert_eq!(envelope_date("x@y Mon Feb 31 00:00:00 2024"), None);
    }

    #[test]
    fn arbitrary_bytes_never_panic() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..5_000 {
            let mut buf = Vec::with_capacity(64);
            for _ in 0..(state % 64) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                buf.push(b" 0123456789:+-MonJanFeb\r\xff"[(state % 25) as usize]);
            }
            let _ = is_envelope_rest(&buf);
            let _ = envelope_date(&String::from_utf8_lossy(&buf));
        }
    }
}
