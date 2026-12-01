//! Interprétation des valeurs de `before:`/`after:`, `older_than:`/`newer_than:`,
//! `larger:`/`smaller:`. Toutes les fonctions retournent `None` sur une valeur invalide
//! (jamais de panique, arithmétique vérifiée).

use chrono::{LocalResult, NaiveDate, TimeZone};

use super::DateZone;

const DAY_SECS: i64 = 86_400;
/// Pas de recherche du premier instant valide d'un jour dont minuit n'existe pas (DST).
const GAP_STEP_MINUTES: i64 = 15;

/// Début (secondes Unix UTC) de la période désignée par `s`, minuit **heure locale** dans
/// `zone` (avec `DateZone::Local`, le décalage est celui en vigueur à cette date-là).
///
/// Formats : `YYYY/MM/DD`, `YYYY-MM-DD`, `DD/MM/YYYY`, `DD-MM-YYYY` (convention française),
/// `YYYY/MM`, `YYYY-MM` (1er du mois), `YYYY` (1er janvier). Jour et mois sur 1 ou 2 chiffres,
/// année sur 4 chiffres, un seul type de séparateur.
pub(super) fn parse_date_start(s: &str, zone: DateZone) -> Option<i64> {
    let date = parse_calendar_date(s)?;
    match zone {
        DateZone::Fixed(offset_secs) => date
            .and_hms_opt(0, 0, 0)?
            .and_utc()
            .timestamp()
            .checked_sub(i64::from(offset_secs)),
        DateZone::Local => midnight_in(&chrono::Local, date),
    }
}

/// Premier instant (secondes Unix UTC) du jour `date` dans le fuseau `tz` : minuit local, le
/// plus tôt des deux s'il est ambigu, ou la fin du saut d'heure s'il n'existe pas.
pub(super) fn midnight_in<Tz: TimeZone>(tz: &Tz, date: NaiveDate) -> Option<i64> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    let steps = DAY_SECS / 60 / GAP_STEP_MINUTES;
    (0..steps).find_map(|step| {
        let local =
            midnight.checked_add_signed(chrono::Duration::minutes(step * GAP_STEP_MINUTES))?;
        match tz.from_local_datetime(&local) {
            LocalResult::Single(t) => Some(t.timestamp()),
            LocalResult::Ambiguous(a, b) => Some(a.timestamp().min(b.timestamp())),
            LocalResult::None => None,
        }
    })
}

/// Date calendaire désignée par `s` (voir [`parse_date_start`] pour les formats).
fn parse_calendar_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    let sep = if s.contains('/') { '/' } else { '-' };
    if s.contains('/') && s.contains('-') {
        return None;
    }
    let parts: Vec<&str> = s.split(sep).collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let short = |p: &str| p.len() <= 2;
    let num = |p: &str| p.parse::<u32>().ok();
    let (year, month, day) = match parts.as_slice() {
        [y] if y.len() == 4 => (num(y)?, 1, 1),
        [y, m] if y.len() == 4 && short(m) => (num(y)?, num(m)?, 1),
        [y, m, d] if y.len() == 4 && short(m) && short(d) => (num(y)?, num(m)?, num(d)?),
        [d, m, y] if y.len() == 4 && short(m) && short(d) => (num(y)?, num(m)?, num(d)?),
        _ => return None,
    };
    NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day)
}

/// Durée relative en secondes : `<n>d` (jours), `<n>w` (semaines), `<n>m` (mois **= 30 jours**),
/// `<n>y` (années **= 365 jours**), unité insensible à la casse. Approximation calendaire
/// assumée (comme Gmail) : `older_than:1m` = plus de 30 × 24 h avant maintenant.
pub(super) fn parse_relative_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    let unit = s.chars().last()?;
    let unit_secs = match unit.to_ascii_lowercase() {
        'd' => DAY_SECS,
        'w' => 7 * DAY_SECS,
        'm' => 30 * DAY_SECS,
        'y' => 365 * DAY_SECS,
        _ => return None,
    };
    // L'unité est ASCII : retirer son octet est sûr.
    let digits = &s[..s.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok()?.checked_mul(unit_secs)
}

/// Taille en octets : `12345`, `500K`, `10M`, `1G` (puissances de 1024), insensible à la casse,
/// suffixe `b`/`o` optionnel (`10MB`, `10Mo`, `12345b`).
pub(super) fn parse_size(s: &str) -> Option<u64> {
    let lower = s.trim().to_ascii_lowercase();
    let s = lower.strip_suffix(['b', 'o']).unwrap_or(&lower);
    let (digits, multiplier) = match s.chars().last()? {
        'k' => (&s[..s.len() - 1], 1024u64),
        'm' => (&s[..s.len() - 1], 1024 * 1024),
        'g' => (&s[..s.len() - 1], 1024 * 1024 * 1024),
        _ => (s, 1),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(multiplier)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(s: &str, offset: i32) -> Option<i64> {
        parse_date_start(s, DateZone::Fixed(offset))
    }

    #[test]
    fn dates() {
        assert_eq!(fixed("2024/01/01", 0), Some(1_704_067_200));
        assert_eq!(fixed("01/01/2024", 3600), Some(1_704_067_200 - 3600));
        assert_eq!(fixed("2024", 0), Some(1_704_067_200));
        assert_eq!(fixed("2024/1", 0), Some(1_704_067_200));
        assert_eq!(fixed("2024/01-01", 0), None);
        assert_eq!(fixed("2024//01", 0), None);
        assert_eq!(fixed("2024/001/01", 0), None);
        assert!(fixed("2024/02/29", 0).is_some());
        assert_eq!(fixed("2023/02/29", 0), None);
        assert_eq!(fixed("", 0), None);
        assert_eq!(fixed("１２３４", 0), None);
        assert!(fixed("0000", i32::MAX).is_some());
        assert!(parse_date_start("2024/07/01", DateZone::Local).is_some());
        assert_eq!(parse_date_start("2024/13/01", DateZone::Local), None);
    }

    /// Fuseau factice « Paris 2024 » : UTC+1, UTC+2 du 31/03 01:00 UTC au 27/10 01:00 UTC.
    /// Variante `midnight_gap` : le passage à l'heure d'été se fait à minuit local (00:00 → 01:00).
    #[derive(Debug, Clone, Copy)]
    struct FakeParis {
        midnight_gap: bool,
    }

    impl FakeParis {
        fn summer_utc(&self) -> (chrono::NaiveDateTime, chrono::NaiveDateTime) {
            let start = if self.midnight_gap {
                // 2024-03-31 00:00 heure d'hiver = 2024-03-30 23:00 UTC.
                NaiveDate::from_ymd_opt(2024, 3, 30).and_then(|d| d.and_hms_opt(23, 0, 0))
            } else {
                NaiveDate::from_ymd_opt(2024, 3, 31).and_then(|d| d.and_hms_opt(1, 0, 0))
            };
            let end = NaiveDate::from_ymd_opt(2024, 10, 27).and_then(|d| d.and_hms_opt(1, 0, 0));
            (start.expect("début"), end.expect("fin"))
        }
        fn offset_at_utc(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
            let (start, end) = self.summer_utc();
            let secs = if *utc >= start && *utc < end {
                7200
            } else {
                3600
            };
            chrono::FixedOffset::east_opt(secs).expect("offset")
        }
    }

    impl TimeZone for FakeParis {
        type Offset = chrono::FixedOffset;
        fn from_offset(_: &chrono::FixedOffset) -> Self {
            FakeParis {
                midnight_gap: false,
            }
        }
        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<chrono::FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).expect("minuit"))
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> LocalResult<chrono::FixedOffset> {
            let candidates: Vec<chrono::FixedOffset> = [3600, 7200]
                .into_iter()
                .filter_map(|secs| {
                    let utc = *local - chrono::Duration::seconds(secs);
                    let offset = self.offset_at_utc(&utc);
                    (offset.local_minus_utc() == secs as i32).then_some(offset)
                })
                .collect();
            match candidates.as_slice() {
                [] => LocalResult::None,
                [one] => LocalResult::Single(*one),
                [a, b, ..] => LocalResult::Ambiguous(*a, *b),
            }
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> chrono::FixedOffset {
            self.offset_at_utc(&utc.and_hms_opt(0, 0, 0).expect("minuit"))
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
            self.offset_at_utc(utc)
        }
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("date")
    }

    fn utc_ts(y: i32, m: u32, d: u32, h: u32) -> i64 {
        day(y, m, d)
            .and_hms_opt(h, 0, 0)
            .expect("heure")
            .and_utc()
            .timestamp()
    }

    #[test]
    fn midnight_uses_the_offset_in_force_on_that_date() {
        let paris = FakeParis {
            midnight_gap: false,
        };
        // Hiver : minuit = 23:00 UTC la veille ; été : 22:00 UTC la veille.
        assert_eq!(
            midnight_in(&paris, day(2024, 1, 15)),
            Some(utc_ts(2024, 1, 14, 23))
        );
        assert_eq!(
            midnight_in(&paris, day(2024, 7, 1)),
            Some(utc_ts(2024, 6, 30, 22))
        );
        // Jours de changement d'heure (à 02:00/03:00 locales) : minuit garde l'ancien décalage.
        assert_eq!(
            midnight_in(&paris, day(2024, 3, 31)),
            Some(utc_ts(2024, 3, 30, 23))
        );
        assert_eq!(
            midnight_in(&paris, day(2024, 10, 27)),
            Some(utc_ts(2024, 10, 26, 22))
        );
    }

    #[test]
    fn nonexistent_midnight_starts_at_end_of_gap() {
        let paris = FakeParis { midnight_gap: true };
        // 00:00 n'existe pas : le jour commence à 01:00 heure d'été = 23:00 UTC la veille.
        assert_eq!(
            midnight_in(&paris, day(2024, 3, 31)),
            Some(utc_ts(2024, 3, 30, 23))
        );
    }

    #[test]
    fn relative() {
        assert_eq!(parse_relative_secs("3d"), Some(3 * DAY_SECS));
        assert_eq!(parse_relative_secs("2W"), Some(14 * DAY_SECS));
        assert_eq!(parse_relative_secs("1m"), Some(30 * DAY_SECS));
        assert_eq!(parse_relative_secs("1y"), Some(365 * DAY_SECS));
        assert_eq!(parse_relative_secs("d"), None);
        assert_eq!(parse_relative_secs("3"), None);
        assert_eq!(parse_relative_secs("-3d"), None);
        assert_eq!(parse_relative_secs("3é"), None);
        assert_eq!(parse_relative_secs("é3d"), None);
        assert_eq!(parse_relative_secs("9223372036854775807y"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("12345"), Some(12_345));
        assert_eq!(parse_size("12345b"), Some(12_345));
        assert_eq!(parse_size("1kO"), Some(1024));
        assert_eq!(parse_size("b"), None);
        assert_eq!(parse_size("kb"), None);
        assert_eq!(parse_size("1.5M"), None);
        assert_eq!(parse_size("ék"), None);
        assert_eq!(parse_size("18446744073709551615G"), None);
    }
}
