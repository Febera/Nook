use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use url::Url;

/// Número de capítulo. Aceita decimais (`196.9`, `76.5`), comuns em scans.
///
/// Implementa `Ord` com `f64::total_cmp`, então pode ser usado em `sort()`,
/// `BTreeMap` etc. Valores não finitos são rejeitados na construção.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct ChapterNumber(f64);

impl ChapterNumber {
    pub fn new(value: f64) -> Option<Self> {
        (value.is_finite() && value >= 0.0).then_some(Self(value))
    }

    pub fn value(self) -> f64 {
        self.0
    }

    /// `true` para capítulos inteiros (2, 3); `false` para decimais (2.5, 196.9).
    pub fn is_whole(self) -> bool {
        self.0.fract() == 0.0
    }
}

impl Eq for ChapterNumber {}

impl PartialOrd for ChapterNumber {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ChapterNumber {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl TryFrom<f64> for ChapterNumber {
    type Error = String;
    fn try_from(v: f64) -> Result<Self, Self::Error> {
        Self::new(v).ok_or_else(|| format!("número de capítulo inválido: {v}"))
    }
}

impl From<ChapterNumber> for f64 {
    fn from(n: ChapterNumber) -> Self {
        n.0
    }
}

impl FromStr for ChapterNumber {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // "203." (visto em URLs do demonic) também é aceito.
        let trimmed = s.trim().trim_end_matches('.');
        trimmed
            .parse::<f64>()
            .map_err(|e| format!("'{s}': {e}"))
            .and_then(Self::try_from)
    }
}

impl fmt::Display for ChapterNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.fract() == 0.0 {
            write!(f, "{}", self.0 as u64)
        } else {
            write!(f, "{}", self.0)
        }
    }
}

/// Data de lançamento. Alguns sites mostram a data exata, outros só "10 days".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ReleaseDate {
    Exact(NaiveDate),
    /// Calculada a partir de um texto relativo; pode errar por algumas horas/dias.
    Approximate(DateTime<Utc>),
}

impl ReleaseDate {
    pub fn date(self) -> NaiveDate {
        match self {
            Self::Exact(d) => d,
            Self::Approximate(dt) => dt.date_naive(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub number: ChapterNumber,
    /// Título exibido pela fonte (ex.: "(S2) Ep. 314 - Colossal Story (3)").
    pub title: Option<String>,
    pub url: Url,
    pub released: Option<ReleaseDate>,
    /// Capítulo pago/bloqueado. O app só lê os gratuitos.
    pub locked: bool,
}

/// Páginas de um capítulo, já na ordem de leitura.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterPages {
    pub chapter_url: Url,
    pub images: Vec<Url>,
    /// `Referer` que precisa ir junto ao baixar as imagens (proteção anti-hotlink).
    pub referer: Url,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_displays() {
        let n: ChapterNumber = "203.".parse().unwrap();
        assert_eq!(n.to_string(), "203");
        let d: ChapterNumber = "196.9".parse().unwrap();
        assert_eq!(d.to_string(), "196.9");
        assert!(d < n);
    }

    #[test]
    fn rejects_garbage() {
        assert!("abc".parse::<ChapterNumber>().is_err());
        assert!(ChapterNumber::new(f64::NAN).is_none());
        assert!(ChapterNumber::new(-1.0).is_none());
    }
}
