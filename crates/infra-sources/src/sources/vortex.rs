//! vortexscans.org (fonte de reserva)
//!
//! - Obra:     `https://vortexscans.org/series/{slug}`
//! - Capítulo: `https://vortexscans.org/series/{slug}/chapter-{n}`
//! - Imagens:  `storage.vortexscans.org/upload/series/{slug}/chapter-{n}/...`
//! - API:      `https://api.vortexscans.org` (usada pelo próprio site; aqui só para busca)
//!
//! O site é TanStack Start + seroval: os dados da página vêm num `<script>` como
//! objetos JavaScript (`{id:735,slug:"omniscient-reader",postTitle:"..."}`), não JSON.
//! O HTML visível mostra só ~24 capítulos, mas `initialChapters` traz todos.

use std::sync::LazyLock;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{
    ChapterInfo, ChapterNumber, ChapterPages, ChapterSource, ReleaseDate, SeriesInfo, SeriesStatus, SourceError,
    SourceId,
};
use regex::Regex;
use scraper::Html;
use serde_json::Value;
use url::Url;

use super::demonic::dedup_keep_order;
use super::host_is;
use crate::html::{first_text, href, img_src, labeled_value, meta, sel, text_of};
use crate::title_match::{self, MATCH_THRESHOLD};
use crate::{HttpClient, dates, numbers};

const DOMAIN: &str = "vortexscans.org";
const API: &str = "https://api.vortexscans.org/";

static STORAGE_IMG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"https://storage\.vortexscans\.org/upload/series/[^"'\s\\)<>]+?\.(?:webp|jpe?g|png|avif|gif)"#)
        .unwrap()
});
/// Um capítulo dentro do `<script>` seroval. Campos na ordem em que o site os emite.
static CHAPTER_OBJ: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\{id:\d+,slug:"(?P<slug>chapter-[^"]+)",number:(?P<num>[\d.]+),title:"(?P<title>(?:[^"\\]|\\.)*)"[^{}]*?createdAt:"(?P<created>[^"]+)"[^{}]*?mangaPostId:(?P<post>\d+)[^{}]*?isLocked:!(?P<locked>[01])"#,
    )
    .unwrap()
});

pub struct VortexScans {
    http: HttpClient,
    base: Url,
}

impl VortexScans {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: Url::parse("https://vortexscans.org/").expect("URL fixa válida"),
        }
    }

    pub fn search_api_url(term: &str) -> Url {
        let mut u = Url::parse(API)
            .expect("URL fixa válida")
            .join("api/query")
            .expect("caminho fixo");
        u.query_pairs_mut()
            .append_pair("page", "1")
            .append_pair("perPage", "20")
            .append_pair("searchTerm", term);
        u
    }

    /// Candidatos da API de busca: (títulos, URL da obra).
    async fn search(&self, term: &str) -> Result<Vec<(Vec<String>, Url)>, SourceError> {
        let json = self
            .http
            .fetch_json(&Self::search_api_url(term), Some(&self.base))
            .await?;
        Ok(parse_search_api(&json, &self.base))
    }
}

#[async_trait]
impl ChapterSource for VortexScans {
    fn id(&self) -> SourceId {
        SourceId::VortexScans
    }

    fn handles(&self, url: &Url) -> bool {
        host_is(url, DOMAIN)
    }

    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError> {
        let series_url = to_series_url(url)?;
        let html = self.http.fetch_html(&series_url, Some(&self.base)).await?;
        parse_series(&html, &series_url, Utc::now())
    }

    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
        let html = self.http.fetch_html(chapter_url, Some(&self.base)).await?;
        parse_pages(&html, chapter_url, &self.base)
    }

    /// Busca pela API do site; se falhar, tenta o slug derivado de cada título.
    async fn find_by_title(&self, titles: &[String]) -> Result<Option<SeriesInfo>, SourceError> {
        let mut last_err = None;

        for term in titles.iter().take(3) {
            match self.search(term).await {
                Ok(candidates) => {
                    if let Some((url, score)) = title_match::pick_best(titles, &candidates) {
                        tracing::debug!(%url, score, "vortex: encontrado pela busca");
                        let info = self.series(url).await?;
                        if !is_novel(&info) {
                            return Ok(Some(info));
                        }
                    }
                }
                Err(e) => {
                    tracing::debug!(error = %e, "vortex: busca pela API falhou");
                    last_err = Some(e);
                    break; // a API está fora; não adianta repetir para cada título
                }
            }
        }

        for title in titles {
            let slug = title_match::slugify_keep_apostrophe(title);
            let Ok(url) = self.base.join(&format!("series/{slug}")) else {
                continue;
            };
            match self.series(&url).await {
                Ok(info)
                    if !is_novel(&info) && title_match::best_score(titles, &all_titles(&info)) >= MATCH_THRESHOLD =>
                {
                    return Ok(Some(info));
                }
                Ok(_) | Err(SourceError::NotFound(_) | SourceError::Parse(_)) => {}
                Err(e) => last_err = Some(e),
            }
        }
        last_err.map_or(Ok(None), Err)
    }
}

fn all_titles(info: &SeriesInfo) -> Vec<String> {
    std::iter::once(info.title.clone())
        .chain(info.alt_titles.iter().cloned())
        .collect()
}

/// `/series/x/chapter-5` → `/series/x`
pub fn to_series_url(url: &Url) -> Result<Url, SourceError> {
    let segs: Vec<&str> = url.path().trim_matches('/').split('/').collect();
    match segs.as_slice() {
        ["series", slug, ..] => {
            let mut out = url.clone();
            out.set_path(&format!("/series/{slug}"));
            out.set_query(None);
            Ok(out)
        }
        _ => Err(SourceError::UnsupportedUrl(url.to_string())),
    }
}

pub fn parse_series(html: &str, url: &Url, now: DateTime<Utc>) -> Result<SeriesInfo, SourceError> {
    let slug = url
        .path()
        .trim_matches('/')
        .split('/')
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let post = PostData::extract(html, &slug);
    let doc = Html::parse_document(html);

    let title = post
        .as_ref()
        .and_then(|p| p.field_str("postTitle"))
        .or_else(|| first_text(&doc, &["h1"]))
        .or_else(|| meta(&doc, "og:title").map(|t| t.split(" | ").next().unwrap_or(&t).trim().to_owned()))
        .ok_or_else(|| SourceError::Parse("vortexscans: título não encontrado".into()))?;

    let cover_url = post
        .as_ref()
        .and_then(|p| p.field_str("featuredImage"))
        .and_then(|s| Url::parse(&s).ok())
        .or_else(|| {
            doc.select(&sel("img"))
                .filter_map(|i| img_src(i, url))
                .find(|u| u.as_str().contains("/featured/"))
                .map(unwrap_wp_proxy)
        });

    let alt_titles = post
        .as_ref()
        .and_then(|p| p.field_str("alternativeTitles"))
        .map(|s| split_alt_titles(&s, &title))
        .unwrap_or_default();

    let status = post
        .as_ref()
        .and_then(|p| p.field_str("seriesStatus"))
        .or_else(|| labeled_value(&doc, "Status"))
        .and_then(|s| SeriesStatus::from_text(&s));

    let kind = post
        .as_ref()
        .and_then(|p| p.field_str("seriesType"))
        .map(|s| capitalize(&s))
        .or_else(|| labeled_value(&doc, "Type"));

    let mut chapters = post
        .as_ref()
        .map(|p| chapters_from_script(html, p.id, url))
        .unwrap_or_default();
    if chapters.is_empty() {
        chapters = chapters_from_links(&doc, url, now);
    }
    if chapters.is_empty() {
        return Err(SourceError::Parse("vortexscans: nenhum capítulo encontrado".into()));
    }

    let mut info = SeriesInfo {
        source: SourceId::VortexScans,
        url: url.clone(),
        title,
        alt_titles,
        cover_url,
        status,
        kind,
        chapters,
    };
    info.normalize_chapters();
    Ok(info)
}

/// Dados do objeto `post:{id:735,slug:"...",...}` da página.
struct PostData<'a> {
    id: u64,
    /// Trecho do HTML a partir do início do objeto (os campos são buscados aqui).
    body: &'a str,
}

impl<'a> PostData<'a> {
    fn extract(html: &'a str, slug: &str) -> Option<Self> {
        let re = Regex::new(&format!(r#"\{{id:(\d+),slug:"{}",postTitle:"#, regex::escape(slug))).ok()?;
        let m = re.captures(html)?;
        let start = m.get(0)?.start();
        let id = m[1].parse().ok()?;
        // O objeto do post é longo, mas não passa de ~20 KB.
        let end = html.len().min(start + 20_000);
        let end = (end..html.len())
            .find(|&i| html.is_char_boundary(i))
            .unwrap_or(html.len());
        Some(Self {
            id,
            body: &html[start..end],
        })
    }

    fn field_str(&self, key: &str) -> Option<String> {
        let re = Regex::new(&format!(r#"[{{,]{key}:"((?:[^"\\]|\\.)*)""#)).ok()?;
        let raw = re.captures(self.body)?.get(1)?.as_str();
        let s = js_unescape(raw);
        (!s.trim().is_empty()).then_some(s)
    }
}

fn chapters_from_script(html: &str, post_id: u64, series_url: &Url) -> Vec<ChapterInfo> {
    let base = format!("{}/", series_url.as_str().trim_end_matches('/'));
    CHAPTER_OBJ
        .captures_iter(html)
        .filter(|c| c["post"].parse::<u64>().ok() == Some(post_id))
        .filter_map(|c| {
            let number: ChapterNumber = c["num"].parse().ok()?;
            let url = Url::parse(&base).ok()?.join(&c["slug"]).ok()?;
            let title = js_unescape(&c["title"]);
            let title = if title.trim().is_empty() {
                format!("Chapter {number}")
            } else {
                format!("Chapter {number} – {title}")
            };
            let released = DateTime::parse_from_rfc3339(&c["created"])
                .ok()
                .map(|d| ReleaseDate::Exact(d.date_naive()));
            Some(ChapterInfo {
                number,
                title: Some(title),
                url,
                released,
                locked: &c["locked"] == "0",
            })
        })
        .collect()
}

/// Fallback: links visíveis no HTML (só os ~24 mais recentes).
fn chapters_from_links(doc: &Html, url: &Url, now: DateTime<Utc>) -> Vec<ChapterInfo> {
    let prefix = format!("{}/chapter-", url.path().trim_end_matches('/'));
    let mut out: Vec<ChapterInfo> = Vec::new();
    for a in doc.select(&sel(r#"a[href*="/chapter-"]"#)) {
        let Some(ch_url) = href(a, url) else { continue };
        if !ch_url.path().starts_with(&prefix) || out.iter().any(|c| c.url == ch_url) {
            continue;
        }
        let Some(number) = numbers::from_chapter_slug(&ch_url) else {
            continue;
        };
        let text = text_of(a);
        let inner = a.html().to_lowercase();
        out.push(ChapterInfo {
            number,
            title: Some(format!("Chapter {number}")),
            released: dates::find_date(&text.replace(&format!("Chapter {number}"), ""), now),
            url: ch_url,
            locked: inner.contains("lucide-lock"),
        });
    }
    out
}

pub fn parse_pages(html: &str, chapter_url: &Url, referer: &Url) -> Result<ChapterPages, SourceError> {
    let doc = Html::parse_document(html);
    let is_page = |u: &Url| {
        let s = u.as_str();
        s.contains("storage.vortexscans.org/upload/series") && !s.contains("/featured/")
    };
    // As páginas do leitor são marcadas com data-reader-page-image="true".
    let mut images: Vec<Url> = doc
        .select(&sel(r#"img[data-reader-page-image]"#))
        .filter_map(|i| img_src(i, chapter_url))
        .map(unwrap_wp_proxy)
        .collect();

    if images.is_empty() {
        let raw = html.replace("\\/", "/");
        images = STORAGE_IMG
            .find_iter(&raw)
            .filter_map(|m| Url::parse(m.as_str()).ok())
            .filter(is_page)
            .collect();
    }
    dedup_keep_order(&mut images);
    if images.is_empty() {
        return Err(SourceError::Parse(
            "vortexscans: nenhuma imagem (capítulo pago ou layout novo)".into(),
        ));
    }
    Ok(ChapterPages {
        chapter_url: chapter_url.clone(),
        images,
        referer: referer.clone(),
    })
}

/// Resposta de `api/query`: objetos com `slug` + `postTitle` (+ `alternativeTitles`).
pub fn parse_search_api(json: &Value, base: &Url) -> Vec<(Vec<String>, Url)> {
    fn walk(v: &Value, base: &Url, out: &mut Vec<(Vec<String>, Url)>) {
        match v {
            Value::Object(m) => {
                if let (Some(slug), Some(title)) = (
                    m.get("slug").and_then(Value::as_str),
                    m.get("postTitle").and_then(Value::as_str),
                ) && !is_novel_post(m, slug)
                    && let Ok(u) = base.join(&format!("series/{slug}"))
                {
                    let mut titles = vec![title.to_owned()];
                    if let Some(alts) = m.get("alternativeTitles").and_then(Value::as_str) {
                        titles.extend(split_alt_titles(alts, title));
                    }
                    out.push((titles, u));
                }
                m.values().for_each(|x| walk(x, base, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, base, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(json, base, &mut out);
    out
}

/// O vortex também publica a novel com o mesmo título (ex.: `omniscient-readers-viewpoint-novel`).
/// O app é só para quadrinhos, então novels ficam de fora da busca.
fn is_novel_post(m: &serde_json::Map<String, Value>, slug: &str) -> bool {
    m.get("isNovel").and_then(Value::as_bool) == Some(true)
        || m.get("seriesType")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case("novel"))
        || slug.ends_with("-novel")
}

fn is_novel(info: &SeriesInfo) -> bool {
    info.kind.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("novel")) || info.url.path().ends_with("-novel")
}

/// "A • B / C" → ["A", "B", "C"], sem repetir o título principal.
fn split_alt_titles(s: &str, main: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in s.split(['•', '/', '\n']).map(str::trim).filter(|t| !t.is_empty()) {
        if t != main && !out.iter().any(|x| x == t) {
            out.push(t.to_owned());
        }
    }
    out
}

fn capitalize(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut c = lower.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Desfaz escapes de string JavaScript (`\"`, `\\`, `\n`, `\xHH`, `\uHHHH`).
fn js_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// `https://i0.wp.com/storage.vortexscans.org/x.png?w=640` → `https://storage.vortexscans.org/x.png`
fn unwrap_wp_proxy(u: Url) -> Url {
    if u.host_str().is_some_and(|h| h.ends_with("wp.com")) {
        let inner = u.path().trim_start_matches('/');
        if let Ok(parsed) = Url::parse(&format!("https://{inner}")) {
            return parsed;
        }
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_js() {
        assert_eq!(js_unescape(r#"Reader\'s \x3Cb\x3E ’"#), "Reader's <b> \u{2019}");
    }

    #[test]
    fn splits_alt_titles() {
        let v = split_alt_titles("A • B / A / C", "C");
        assert_eq!(v, ["A", "B"]);
    }

    #[test]
    fn search_api_shape() {
        let json: Value = serde_json::from_str(
            r#"{"posts":[{"id":735,"slug":"omniscient-reader","postTitle":"Omniscient Reader's Viewpoint","alternativeTitles":"ORV • Omniscient Reader"}],"totalCount":1}"#,
        )
        .unwrap();
        let base = Url::parse("https://vortexscans.org/").unwrap();
        let c = parse_search_api(&json, &base);
        assert_eq!(c[0].1.as_str(), "https://vortexscans.org/series/omniscient-reader");
        assert_eq!(c[0].0.len(), 3);
    }

    #[test]
    fn search_api_skips_novels() {
        let json: Value = serde_json::from_str(
            r#"{"posts":[
                {"slug":"omniscient-reader","postTitle":"Omniscient Reader's Viewpoint","seriesType":"MANHWA"},
                {"slug":"omniscient-readers-viewpoint-novel","postTitle":"Omniscient Reader's Viewpoint","seriesType":"NOVEL"},
                {"slug":"x-novel","postTitle":"X","isNovel":true}
            ]}"#,
        )
        .unwrap();
        let base = Url::parse("https://vortexscans.org/").unwrap();
        let c = parse_search_api(&json, &base);
        assert_eq!(c.len(), 1);
        assert!(c[0].1.as_str().ends_with("/series/omniscient-reader"));
    }
}
