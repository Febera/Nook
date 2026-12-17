//! roliascan.com (tema "mangapeak"; site 100% gratuito, nada bloqueado)
//!
//! - Obra:      `https://roliascan.com/manga/{slug}/` — título, alternativo, capa e
//!   `data-manga-id` no HTML; tipo e status no JSON-LD `ComicSeries`.
//! - Capítulos: `GET /auth/manga-chapters?manga_id={id}&offset=0&limit=500&order=DESC` (JSON,
//!   sem login). Datas só relativas ("9 months ago") → data aproximada.
//! - Capítulo:  `https://roliascan.com/read/{slug}/ch{n}-{chapter_id}/`
//! - Páginas:   `GET /auth/chapter-content?chapter_id={id}` (JSON com `images`), hospedadas em
//!   `mangataro.yachts`. A imagem de encerramento do site (`rolia-end.webp`) é descartada.

use std::sync::LazyLock;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{
    ChapterInfo, ChapterNumber, ChapterPages, ChapterSource, SeriesInfo, SeriesStatus, SourceError, SourceId,
};
use regex::Regex;
use scraper::Html;
use serde_json::Value;
use url::Url;

use super::host_is;
use crate::html::{first_text, meta, sel, squash, text_of};
use crate::{HttpClient, dates};

const DOMAIN: &str = "roliascan.com";
const BASE: &str = "https://roliascan.com/";
/// Capítulos por pedido (o próprio site usa 500).
const PAGE_SIZE: usize = 500;
/// Limite de segurança: 20 × 500 = 10 mil capítulos.
const MAX_REQUESTS: usize = 20;

/// `/read/{slug}/ch{n}-{id}/` → (slug, id)
static READ_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/read/([^/]+)/ch[^/]*-(\d+)/?$").unwrap());
/// `/manga/{slug}/`
static MANGA_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/manga/([^/]+)/?$").unwrap());
static MANGA_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"data-manga-id="(\d+)""#).unwrap());

pub struct RoliaScan {
    http: HttpClient,
    base: Url,
}

impl RoliaScan {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: Url::parse(BASE).expect("URL fixa válida"),
        }
    }

    fn chapters_api(&self, manga_id: &str, offset: usize) -> Url {
        let mut u = self.base.join("auth/manga-chapters").expect("caminho fixo");
        u.query_pairs_mut()
            .append_pair("manga_id", manga_id)
            .append_pair("offset", &offset.to_string())
            .append_pair("limit", &PAGE_SIZE.to_string())
            .append_pair("order", "DESC");
        u
    }

    fn content_api(&self, chapter_id: &str) -> Url {
        let mut u = self.base.join("auth/chapter-content").expect("caminho fixo");
        u.query_pairs_mut().append_pair("chapter_id", chapter_id);
        u
    }
}

/// Página da obra a partir da URL da obra ou de um capítulo.
pub fn to_series_url(url: &Url) -> Result<Url, SourceError> {
    let unsupported = || SourceError::UnsupportedUrl(url.to_string());
    let slug = MANGA_PATH
        .captures(url.path())
        .or_else(|| READ_PATH.captures(url.path()))
        .map(|c| c[1].to_string())
        .ok_or_else(unsupported)?;
    Url::parse(&format!("{BASE}manga/{slug}/")).map_err(|_| unsupported())
}

/// Id interno do capítulo (`.../ch2-63133/` → "63133").
pub fn chapter_id(url: &Url) -> Option<String> {
    READ_PATH.captures(url.path()).map(|c| c[2].to_string())
}

/// Dados da obra que estão no HTML (os capítulos vêm depois, da API). Devolve (obra, manga_id).
pub fn parse_series_page(html: &str, url: &Url) -> Result<(SeriesInfo, String), SourceError> {
    let manga_id = MANGA_ID
        .captures(html)
        .map(|c| c[1].to_string())
        .ok_or_else(|| SourceError::Parse("roliascan: data-manga-id não encontrado na página da obra".into()))?;
    let doc = Html::parse_document(html);

    let title =
        first_text(&doc, &["h1"]).ok_or_else(|| SourceError::Parse("roliascan: título não encontrado".into()))?;
    // O alternativo é o <p> logo depois do <h1> (aparece duas vezes: versão mobile e desktop).
    let mut alt_titles: Vec<String> = Vec::new();
    for p in doc.select(&sel("h1 + p")) {
        for t in text_of(p)
            .split([',', ';', '/'])
            .map(squash)
            .filter(|t| !t.is_empty() && *t != title)
        {
            if !alt_titles.contains(&t) {
                alt_titles.push(t);
            }
        }
    }

    let cover_url = meta(&doc, "og:image").and_then(|s| Url::parse(&s).ok());

    // Tipo e status no JSON-LD da série.
    let (mut kind, mut status) = (None, None);
    for script in doc.select(&sel(r#"script[type="application/ld+json"]"#)) {
        let Ok(json) = serde_json::from_str::<Value>(&script.inner_html()) else {
            continue;
        };
        if json["@type"] == "ComicSeries" {
            kind = json["genre"].as_str().map(str::to_owned);
            status = json["status"].as_str().and_then(SeriesStatus::from_text);
        }
    }

    let info = SeriesInfo {
        source: SourceId::RoliaScan,
        url: url.clone(),
        title,
        alt_titles,
        cover_url,
        status,
        kind,
        chapters: Vec::new(),
    };
    Ok((info, manga_id))
}

/// Resposta de `/auth/manga-chapters`. Devolve os capítulos e se há mais páginas.
pub fn parse_chapters_json(json: &Value, now: DateTime<Utc>) -> Result<(Vec<ChapterInfo>, bool), SourceError> {
    if json["success"] != true {
        return Err(SourceError::Parse(format!(
            "roliascan: lista de capítulos recusada ({})",
            json["message"].as_str().unwrap_or("sem mensagem")
        )));
    }
    let items = json["chapters"]
        .as_array()
        .ok_or_else(|| SourceError::Parse("roliascan: resposta sem \"chapters\"".into()))?;
    let chapters = items
        .iter()
        .filter_map(|c| {
            let number: ChapterNumber = str_or_num(&c["chapter"])?.parse().ok()?;
            let url = Url::parse(c["url"].as_str()?).ok()?;
            let title = c["title"].as_str().map(squash).filter(|t| !t.is_empty());
            let released = c["date"].as_str().and_then(|d| dates::find_date(d, now));
            // Site gratuito: nenhum capítulo é marcado como pago.
            Some(ChapterInfo {
                number,
                title,
                url,
                released,
                locked: false,
            })
        })
        .collect();
    Ok((chapters, json["has_more"] == true))
}

/// Resposta de `/auth/chapter-content`.
pub fn parse_content_json(json: &Value, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
    if json["success"] != true {
        let reason = json["message"]
            .as_str()
            .unwrap_or("o site não liberou o capítulo")
            .to_owned();
        return Err(SourceError::Blocked { reason });
    }
    let images: Vec<Url> = json["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| Url::parse(v.as_str()?).ok())
        .filter(|u| !u.path().contains("rolia-end"))
        .collect();
    if images.is_empty() {
        return Err(SourceError::Parse(format!(
            "roliascan: capítulo sem imagens ({chapter_url})"
        )));
    }
    Ok(ChapterPages {
        chapter_url: chapter_url.clone(),
        images,
        referer: Url::parse(BASE).expect("URL fixa válida"),
    })
}

/// A API às vezes manda número como texto ("133").
fn str_or_num(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_f64().map(|n| n.to_string()))
}

#[async_trait]
impl ChapterSource for RoliaScan {
    fn id(&self) -> SourceId {
        SourceId::RoliaScan
    }

    fn handles(&self, url: &Url) -> bool {
        host_is(url, DOMAIN)
    }

    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError> {
        let series_url = to_series_url(url)?;
        let html = self.http.fetch_html(&series_url, Some(&self.base)).await?;
        let (mut info, manga_id) = parse_series_page(&html, &series_url)?;

        let now = Utc::now();
        for page in 0..MAX_REQUESTS {
            let json = self
                .http
                .fetch_json(&self.chapters_api(&manga_id, page * PAGE_SIZE), Some(&series_url))
                .await?;
            let (chapters, has_more) = parse_chapters_json(&json, now)?;
            let got = chapters.len();
            info.chapters.extend(chapters);
            if !has_more || got == 0 {
                break;
            }
        }
        info.normalize_chapters();
        Ok(info)
    }

    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
        let id = chapter_id(chapter_url).ok_or_else(|| SourceError::UnsupportedUrl(chapter_url.to_string()))?;
        let json = self.http.fetch_json(&self.content_api(&id), Some(chapter_url)).await?;
        parse_content_json(&json, chapter_url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let ch = Url::parse("https://roliascan.com/read/the-boxer/ch2-63133/").unwrap();
        assert_eq!(chapter_id(&ch).as_deref(), Some("63133"));
        assert_eq!(
            to_series_url(&ch).unwrap().as_str(),
            "https://roliascan.com/manga/the-boxer/"
        );
        let m = Url::parse("https://roliascan.com/manga/the-boxer").unwrap();
        assert_eq!(
            to_series_url(&m).unwrap().as_str(),
            "https://roliascan.com/manga/the-boxer/"
        );
        assert!(to_series_url(&Url::parse("https://roliascan.com/browse/").unwrap()).is_err());
    }

    #[test]
    fn content_errors() {
        let u = Url::parse("https://roliascan.com/read/x/ch1-1/").unwrap();
        let denied = serde_json::json!({"success": false, "message": "Access Restricted"});
        assert!(
            matches!(parse_content_json(&denied, &u), Err(SourceError::Blocked { reason }) if reason == "Access Restricted")
        );
        let only_end = serde_json::json!({"success": true, "images": ["https://roliascan.org/storage/rolia-end.webp"]});
        assert!(matches!(parse_content_json(&only_end, &u), Err(SourceError::Parse(_))));
    }
}
