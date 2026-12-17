//! Interpretação de datas absolutas ("2026-04-01", "Dec 8, 2026") e relativas
//! ("10 days", "2 hours ago", "New").

use std::sync::LazyLock;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use domain::ReleaseDate;
use regex::Regex;

static ISO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})\b").unwrap());
static EN_LONG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(\d{1,2}),?\s+(\d{4})\b").unwrap()
});
static RELATIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d+|an?|one)\s*(second|sec|minute|min|hour|hr|day|week|month|year|yr)s?\b").unwrap()
});

/// Procura uma data em qualquer parte do texto.
pub fn find_date(text: &str, now: DateTime<Utc>) -> Option<ReleaseDate> {
    find_absolute(text)
        .map(ReleaseDate::Exact)
        .or_else(|| find_relative(text, now).map(ReleaseDate::Approximate))
}

pub fn find_absolute(text: &str) -> Option<NaiveDate> {
    if let Some(c) = ISO.captures(text) {
        let (y, m, d) = (c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?);
        return NaiveDate::from_ymd_opt(y, m, d);
    }
    if let Some(c) = EN_LONG.captures(text) {
        let month = match c[1].to_lowercase().as_str() {
            "jan" => 1,
            "feb" => 2,
            "mar" => 3,
            "apr" => 4,
            "may" => 5,
            "jun" => 6,
            "jul" => 7,
            "aug" => 8,
            "sep" => 9,
            "oct" => 10,
            "nov" => 11,
            "dec" => 12,
            _ => return None,
        };
        return NaiveDate::from_ymd_opt(c[3].parse().ok()?, month, c[2].parse().ok()?);
    }
    None
}

pub fn find_relative(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let lower = text.to_lowercase();
    if lower
        .split_whitespace()
        .any(|w| matches!(w, "new" | "today" | "now" | "just"))
    {
        return Some(now);
    }
    if lower.contains("yesterday") {
        return Some(now - Duration::days(1));
    }
    let c = RELATIVE.captures(&lower)?;
    let n: i64 = match &c[1] {
        "a" | "an" | "one" => 1,
        digits => digits.parse().ok()?,
    };
    let delta = match &c[2] {
        "second" | "sec" => Duration::seconds(n),
        "minute" | "min" => Duration::minutes(n),
        "hour" | "hr" => Duration::hours(n),
        "day" => Duration::days(n),
        "week" => Duration::weeks(n),
        "month" => Duration::days(n * 30),
        "year" | "yr" => Duration::days(n * 365),
        _ => return None,
    };
    Some(now - delta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 11, 12, 0, 0).unwrap()
    }

    #[test]
    fn absolute_formats() {
        assert_eq!(
            find_absolute("Chapter 223 2026-03-19"),
            NaiveDate::from_ymd_opt(2026, 3, 19)
        );
        assert_eq!(find_absolute("Dec 8, 2026"), NaiveDate::from_ymd_opt(2026, 12, 8));
        assert_eq!(find_absolute("Sept 1 2025"), NaiveDate::from_ymd_opt(2025, 9, 1));
    }

    #[test]
    fn relative_formats() {
        assert_eq!(find_relative("10 days", now()), Some(now() - Duration::days(10)));
        assert_eq!(find_relative("2 hours ago", now()), Some(now() - Duration::hours(2)));
        assert_eq!(find_relative("an hour ago", now()), Some(now() - Duration::hours(1)));
        assert_eq!(find_relative("New", now()), Some(now()));
        assert_eq!(find_relative("Chapter 5", now()), None);
    }
}
