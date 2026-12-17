//! demonicscans.org
//!
//! - Obra:     `https://demonicscans.org/manga/{Titulo-Com-Hifens}`
//! - Capítulo: `https://demonicscans.org/chaptered.php?manga={id}&chapter={n}`
//! - Imagens:  `cdn*.demoniclibs.com/...`, exigem `Referer: https://demonicscans.org/`

use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{ChapterInfo, ChapterPages, ChapterSource, SeriesInfo, SeriesStatus, SourceError, SourceId};
use scraper::Html;
use url::Url;

use super::host_is;
use crate::html::{first_text, href, img_src, labeled_value, meta, sel, text_of};
use crate::{HttpClient, dates, numbers};

const DOMAIN: &str = "demonicscans.org";

pub struct DemonicScans {
    http: HttpClient,
    base: Url,
}

impl DemonicScans {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: Url::parse("https://demonicscans.org/").expect("URL fixa válida"),
        }
    }
}

#[async_trait]
impl ChapterSource for DemonicScans {
    fn id(&self) -> SourceId {
        SourceId::DemonicScans
    }

    fn handles(&self, url: &Url) -> bool {
        host_is(url, DOMAIN)
    }

    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError> {
        // URL de capítulo (chaptered.php): a página tem um link para a obra no título.
        let series_url = if url.path().ends_with("chaptered.php") {
            let html = self.http.fetch_html(url, Some(&self.base)).await?;
            series_url_from_chapter(&html, url)
                .ok_or_else(|| SourceError::Parse("demonicscans: link da obra não encontrado no capítulo".into()))?
        } else {
            url.clone()
        };
        let html = self.http.fetch_html(&series_url, Some(&self.base)).await?;
        parse_series(&html, &series_url, Utc::now())
    }

    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
        let html = self.http.fetch_html(chapter_url, Some(&self.base)).await?;
        parse_pages(&html, chapter_url, &self.base)
    }
}

pub fn parse_series(html: &str, url: &Url, now: DateTime<Utc>) -> Result<SeriesInfo, SourceError> {
    let doc = Html::parse_document(html);

    let title = first_text(&doc, &["h1.big-fat-titles", "#manga-info-container h1", "h1"])
        .or_else(|| meta(&doc, "og:title"))
        .ok_or_else(|| SourceError::Parse("demonicscans: título não encontrado".into()))?;

    let cover_url = ["#manga-page img", "img.border-box", r#"img[src*="thumbnails"]"#]
        .iter()
        .find_map(|css| doc.select(&sel(css)).find_map(|i| img_src(i, url)))
        .or_else(|| meta(&doc, "og:image").and_then(|s| url.join(&s).ok()));

    let status = labeled_value(&doc, "Status").and_then(|s| SeriesStatus::from_text(&s));
    let alt_titles = labeled_value(&doc, "Alternatives")
        .map(|s| {
            s.split([';', ','])
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    // A lista oficial fica em `#chapters-list a.chplinks`; o fallback pega qualquer link de capítulo.
    let preferred = sel("#chapters-list a.chplinks");
    let generic = sel(r#"a[href*="chaptered.php"]"#);
    let anchors: Vec<_> = {
        let p: Vec<_> = doc.select(&preferred).collect();
        if p.is_empty() {
            doc.select(&generic).collect()
        } else {
            p
        }
    };

    // Deduplica por número, preferindo a entrada que tem data (botões "Ler primeiro" não têm).
    let mut by_number: HashMap<String, ChapterInfo> = HashMap::new();
    for a in anchors {
        let Some(chapter_url) = href(a, url) else { continue };
        let text = text_of(a);
        let Some(number) = numbers::from_query(&chapter_url, "chapter").or_else(|| numbers::from_text(&text)) else {
            continue;
        };
        let info = ChapterInfo {
            number,
            title: Some(format!("Chapter {number}")),
            url: chapter_url,
            released: dates::find_date(&text, now),
            locked: false, // demonicscans não tem capítulos pagos
        };
        let key = number.to_string();
        let keep_existing = by_number.get(&key).is_some_and(|old| old.released.is_some());
        if !keep_existing {
            by_number.insert(key, info);
        }
    }

    if by_number.is_empty() {
        return Err(SourceError::Parse("demonicscans: nenhum capítulo encontrado".into()));
    }

    let mut info = SeriesInfo {
        source: SourceId::DemonicScans,
        url: url.clone(),
        title,
        alt_titles,
        cover_url,
        status,
        kind: None,
        chapters: by_number.into_values().collect(),
    };
    info.normalize_chapters();
    Ok(info)
}

/// Na página de capítulo, `.chapter-info h1 a` aponta para `/manga/{Titulo}`.
pub fn series_url_from_chapter(html: &str, chapter_url: &Url) -> Option<Url> {
    let doc = Html::parse_document(html);
    doc.select(&sel(r#".chapter-info h1 a[href*="/manga/"], a[href^="/manga/"]"#))
        .find_map(|a| href(a, chapter_url))
}

pub fn parse_pages(html: &str, chapter_url: &Url, referer: &Url) -> Result<ChapterPages, SourceError> {
    let doc = Html::parse_document(html);
    // As páginas reais têm `onerror="tryAgain(this)"` e ficam em CDNs externos
    // (mangareadon.org, demoniclibs.com...). O banner "free_ads.jpg" também usa
    // `.imgholder`, mas fica dentro de um <a> e no próprio demonicscans.org.
    let is_page = |u: &Url| !host_is(u, DOMAIN);
    let mut images: Vec<Url> = doc
        .select(&sel("img.imgholder[onerror]"))
        .filter_map(|i| img_src(i, chapter_url))
        .filter(is_page)
        .collect();
    if images.is_empty() {
        images = doc
            .select(&sel("img.imgholder"))
            .filter(|i| {
                !i.ancestors()
                    .filter_map(scraper::ElementRef::wrap)
                    .any(|a| a.value().name() == "a")
            })
            .filter_map(|i| img_src(i, chapter_url))
            .filter(is_page)
            .collect();
    }
    dedup_keep_order(&mut images);
    if images.is_empty() {
        return Err(SourceError::Parse("demonicscans: nenhuma imagem no capítulo".into()));
    }
    Ok(ChapterPages {
        chapter_url: chapter_url.clone(),
        images,
        referer: referer.clone(),
    })
}

/// O próprio site troca `demoniclibs` por `librarydm` quando a imagem falha.
/// O cache de imagens (etapa 1) usa isto como segunda tentativa.
pub fn alternate_image_url(url: &Url) -> Option<Url> {
    let s = url.as_str();
    s.contains("demoniclibs")
        .then(|| Url::parse(&s.replace("demoniclibs", "librarydm")).ok())
        .flatten()
}

pub(crate) fn dedup_keep_order(v: &mut Vec<Url>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|u| seen.insert(u.as_str().to_owned()));
}
