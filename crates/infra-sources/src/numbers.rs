//! Extração do número do capítulo a partir de URL ou texto.

use std::sync::LazyLock;

use domain::ChapterNumber;
use regex::Regex;
use url::Url;

static LABELED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:chapter|chap|ch|episode|ep)\.?\s*-?\s*(\d+(?:\.\d+)?)").unwrap());
static ANY_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?").unwrap());
static CHAPTER_SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"chapter-(\d+(?:\.\d+)?)").unwrap());

/// Valor de um parâmetro de query (`?chapter=203`).
pub fn from_query(url: &Url, key: &str) -> Option<ChapterNumber> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.parse().ok())
}

/// `/series/x/chapter-76.5` → 76.5
pub fn from_chapter_slug(url: &Url) -> Option<ChapterNumber> {
    CHAPTER_SLUG.captures(url.path()).and_then(|c| c[1].parse().ok())
}

/// "Chapter 223.9 2026-04-01" → 223.9. Prefere números rotulados; senão, o primeiro número.
pub fn from_text(text: &str) -> Option<ChapterNumber> {
    LABELED
        .captures(text)
        .and_then(|c| c[1].parse().ok())
        .or_else(|| ANY_NUMBER.find(text).and_then(|m| m.as_str().parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_numbers() {
        let u = Url::parse("https://demonicscans.org/chaptered.php?manga=1698&chapter=223.9").unwrap();
        assert_eq!(from_query(&u, "chapter").unwrap().to_string(), "223.9");
        let v = Url::parse("https://vortexscans.org/series/a-b/chapter-76.5").unwrap();
        assert_eq!(from_chapter_slug(&v).unwrap().to_string(), "76.5");
        assert_eq!(from_text("Chapter 223 2026-03-19").unwrap().to_string(), "223");
        assert_eq!(from_text("Ep. 12 - Start").unwrap().to_string(), "12");
    }
}
