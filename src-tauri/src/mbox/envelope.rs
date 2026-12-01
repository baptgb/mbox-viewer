//! Reconnaissance et analyse des lignes d'enveloppe mbox (`From <expéditeur> <date asctime>`).
//!
//! Variantes acceptées (non exhaustif) :
//! - `From user@example.com Sat Jan  3 01:05:34 1996` (classique, jour sur deux espaces) ;
//! - `From 1234567890123456789@xxx Mon Jan 01 00:00:00 +0000 2024` (Gmail Takeout) ;
//! - `From - Mon Jan 01 00:00:00 2024` (Thunderbird) ;
//! - `From MAILER-DAEMON Fri Jul  8 12:08:34 2011` ;
//! - fuseau numérique ou alphabétique avant/après l'année, jour de semaine absent,
//!   heure sans secondes, expéditeur vide.
//!
//! Tout est borné : aucune allocation, aucune panique sur une entrée arbitraire.

use chrono::NaiveDate;

/// Longueur maximale (octets) d'une ligne d'enveloppe examinée. Au-delà, la ligne n'est
/// pas considérée comme une enveloppe (évite de valider des lignes géantes de corps).
pub(crate) const MAX_ENVELOPE_LINE: usize = 1024;

/// Nombre maximal de jetons que peut occuper l'expéditeur (adresses avec espaces citées).
const MAX_SENDER_TOKENS: usize = 3;

/// Nombre maximal de jetons à analyser sur une ligne d'enveloppe.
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
    let rest = rest.strip_suffix(b"\r").unwrap_or(rest);
    let mut tokens: [&[u8]; MAX_TOKENS] = [&[]; MAX_TOKENS];
    let mut count = 0usize;
    for token in rest
        .split(|b| *b == b' ' || *b == b'\t')
        .filter(|t| !t.is_empty())
    {
        if count == MAX_TOKENS {
            return None;
        }
        if let Some(slot) = tokens.get_mut(count) {
            *slot = token;
        }
        count += 1;
    }
    let tokens = tokens.get(..count)?;
    // L'expéditeur occupe 0 à MAX_SENDER_TOKENS jetons ; la date suit immédiatement.
    (0..=MAX_SENDER_TOKENS.min(count)).find_map(|start| parse_asctime(tokens.get(start..)?))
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
    let tail = tokens.get(idx + 3..)?;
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
    Some(AscTime {
        year: i32::try_from(year).ok()?,
        month,
        day,
        hour,
        minute,
        second,
        offset_secs,
    })
}

fn is_weekday(token: &[u8]) -> bool {
    let token = token.strip_suffix(b",").unwrap_or(token);
    const DAYS: [&[u8]; 7] = [b"mon", b"tue", b"wed", b"thu", b"fri", b"sat", b"sun"];
    token.len() == 3 && DAYS.iter().any(|d| d.eq_ignore_ascii_case(token))
}

fn month_number(token: &[u8]) -> Option<u32> {
    const MONTHS: [&[u8]; 12] = [
        b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov",
        b"dec",
    ];
    if token.len() != 3 {
        return None;
    }
    let pos = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(token))?;
    u32::try_from(pos + 1).ok()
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

/// Fuseau : `+hhmm`/`-hhmm` → `Some(Some(décalage))` ; abréviation alphabétique (`UTC`, `CEST`)
/// → `Some(None)` (ignorée, on suppose UTC) ; autre chose → `None` (pas une enveloppe).
fn parse_zone(token: &[u8]) -> Option<Option<i64>> {
    match token.split_first() {
        Some((sign @ (b'+' | b'-'), digits)) if digits.len() == 4 => {
            let value = parse_number(digits, 4, 4)?;
            let (hours, minutes) = (value / 100, value % 100);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let secs = i64::from(hours * 3600 + minutes * 60);
            Some(Some(if *sign == b'-' { -secs } else { secs }))
        }
        _ if (1..=5).contains(&token.len()) && token.iter().all(u8::is_ascii_alphabetic) => {
            Some(None)
        }
        _ => None,
    }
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
