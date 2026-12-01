//! Interprétation des valeurs de `before:`/`after:`, `older_than:`/`newer_than:`,
//! `larger:`/`smaller:`. Toutes les fonctions retournent `None` sur une valeur invalide
//! (jamais de panique, arithmétique vérifiée).

use chrono::NaiveDate;

const DAY_SECS: i64 = 86_400;

/// Début (secondes Unix UTC) de la période désignée par `s`, minuit **heure locale**
/// (`tz_offset_secs` = heure locale − UTC).
///
/// Formats : `YYYY/MM/DD`, `YYYY-MM-DD`, `DD/MM/YYYY`, `DD-MM-YYYY` (convention française),
/// `YYYY/MM`, `YYYY-MM` (1er du mois), `YYYY` (1er janvier). Jour et mois sur 1 ou 2 chiffres,
/// année sur 4 chiffres, un seul type de séparateur.
pub(super) fn parse_date_start(s: &str, tz_offset_secs: i32) -> Option<i64> {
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
    let year = i32::try_from(year).ok()?;
    let midnight_utc = NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_opt(0, 0, 0)?
        .and_utc()
        .timestamp();
    midnight_utc.checked_sub(i64::from(tz_offset_secs))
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

    #[test]
    fn dates() {
        assert_eq!(parse_date_start("2024/01/01", 0), Some(1_704_067_200));
        assert_eq!(
            parse_date_start("01/01/2024", 3600),
            Some(1_704_067_200 - 3600)
        );
        assert_eq!(parse_date_start("2024", 0), Some(1_704_067_200));
        assert_eq!(parse_date_start("2024/1", 0), Some(1_704_067_200));
        assert_eq!(parse_date_start("2024/01-01", 0), None);
        assert_eq!(parse_date_start("2024//01", 0), None);
        assert_eq!(parse_date_start("2024/001/01", 0), None);
        assert!(parse_date_start("2024/02/29", 0).is_some());
        assert_eq!(parse_date_start("2023/02/29", 0), None);
        assert_eq!(parse_date_start("", 0), None);
        assert_eq!(parse_date_start("１２３４", 0), None);
        assert!(parse_date_start("0000", i32::MAX).is_some());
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
