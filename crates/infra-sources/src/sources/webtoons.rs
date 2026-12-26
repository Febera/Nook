//! webtoons.com
//!
//! - Obra:     `https://www.webtoons.com/en/{genero}/{slug}/list?title_no={id}` (10 episódios por página, `&page=N`)
//! - Episódio: `.../{ep-slug}/viewer?title_no={id}&episode_no={n}`
//! - Imagens:  `webtoon-phinf.pstatic.net`, exigem `Referer: https://www.webtoons.com/`
//!
//! O número do capítulo usado no app é o `episode_no` (sequencial e estável);
//! o texto do site ("(S2) Ep. 314 - ...") vai em `title`.
//!
//! Exceção, o Canvas (`/canvas/` ou `/challenge/`): ali o `episode_no` é um contador interno do
//! site e o primeiro episódio visível pode ser o 4 (os 1–3 foram apagados), então a numeração
//! é refeita para começar em 1 (veja [`renumber_canvas`]). Canvas não tem episódios pagos.

use std::collections::BTreeMap;

use futures::stream::{self, StreamExt};
use serde_json::Value;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{
    ChapterInfo, ChapterNumber, ChapterPages, ChapterSource, SeriesInfo, SeriesStatus, SourceError, SourceId,
};
use scraper::{ElementRef, Html};
use url::Url;

use super::demonic::dedup_keep_order;
use super::host_is;
use crate::html::{first_text, href, img_src, meta, sel, squash, text_of};
use crate::{HttpClient, dates, numbers};

const DOMAIN: &str = "webtoons.com";
/// Limite de segurança para séries muito longas (10 ep/página → 1500 episódios).
const MAX_PAGES: u32 = 150;
/// Páginas da lista baixadas ao mesmo tempo (sem exagerar, para não ser bloqueado).
const PARALLEL_PAGES: usize = 6;

pub struct Webtoons {
    http: HttpClient,
    base: Url,
}

impl Webtoons {
    fn page_url(&self, list_url: &Url, page: u32) -> Url {
        let mut u = list_url.clone();
        u.query_pairs_mut().append_pair("page", &page.to_string());
        u
    }

    /// `GET m.webtoons.com/api/v1/webtoon/{title_no}/episodes?pageSize=99999`
    async fn episodes_from_mobile_api(
        &self,
        list_url: &Url,
        now: DateTime<Utc>,
    ) -> Result<Vec<ChapterInfo>, SourceError> {
        let title_no = list_url
            .query_pairs()
            .find(|(k, _)| k == "title_no")
            .map(|(_, v)| v.into_owned())
            .ok_or_else(|| SourceError::UnsupportedUrl(list_url.to_string()))?;
        let api = Url::parse(&format!(
            "https://m.webtoons.com/api/v1/webtoon/{title_no}/episodes?pageSize=99999"
        ))
        .map_err(|e| SourceError::Parse(e.to_string()))?;
        let referer = Url::parse("https://m.webtoons.com/").expect("URL fixa válida");
        let json = self.http.fetch_json(&api, Some(&referer)).await?;
        Ok(parse_mobile_api(&json, &self.base, now))
    }

    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: Url::parse("https://www.webtoons.com/").expect("URL fixa válida"),
        }
    }
}

/// Uma página da lista: metadados (só na primeira) + episódios.
pub struct ListPage {
    pub meta: Option<SeriesInfo>,
    pub episodes: Vec<ChapterInfo>,
}

#[async_trait]
impl ChapterSource for Webtoons {
    fn id(&self) -> SourceId {
        SourceId::Webtoons
    }

    fn handles(&self, url: &Url) -> bool {
        host_is(url, DOMAIN)
    }

    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError> {
        let list_url = to_list_url(url)?;
        let now = Utc::now();

        // Página 1: metadados + os 10 episódios mais novos.
        let first_url = self.page_url(&list_url, 1);
        let html = self.http.fetch_html(&first_url, Some(&self.base)).await?;
        let first = parse_list_page(&html, &first_url, now, true)?;
        let mut info = first
            .meta
            .ok_or_else(|| SourceError::Parse("webtoons: metadados não encontrados".into()))?;
        info.url = list_url.clone();

        let mut all: BTreeMap<ChapterNumber, ChapterInfo> = first.episodes.into_iter().map(|e| (e.number, e)).collect();
        let newest = all.keys().next_back().copied();

        // 1ª tentativa: API do site mobile (uma requisição com todos os episódios).
        match self.episodes_from_mobile_api(&list_url, now).await {
            Ok(eps) if eps.len() >= all.len() => {
                tracing::debug!(count = eps.len(), "webtoons: episódios via API mobile");
                for ep in eps {
                    all.entry(ep.number).or_insert(ep);
                }
            }
            other => {
                if let Err(e) = other {
                    tracing::debug!(error = %e, "webtoons: API mobile indisponível, usando paginação");
                }
                // 2ª tentativa: páginas da lista em paralelo (10 episódios por página).
                let pages = newest
                    .map_or(1, |n| (n.value() / 10.0).ceil() as u32)
                    .clamp(1, MAX_PAGES);
                let results: Vec<_> = stream::iter(2..=pages)
                    .map(|p| {
                        let page_url = self.page_url(&list_url, p);
                        async move {
                            let html = self.http.fetch_html(&page_url, Some(&self.base)).await?;
                            parse_list_page(&html, &page_url, now, false)
                        }
                    })
                    .buffer_unordered(PARALLEL_PAGES)
                    .collect()
                    .await;
                for r in results {
                    for ep in r?.episodes {
                        all.entry(ep.number).or_insert(ep);
                    }
                }
            }
        }

        info.chapters = all.into_values().collect();
        if info.chapters.is_empty() {
            return Err(SourceError::Parse("webtoons: nenhum episódio encontrado".into()));
        }
        if is_canvas(&list_url) {
            renumber_canvas(&mut info.chapters);
        }
        info.normalize_chapters();
        Ok(info)
    }

    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
        let html = self.http.fetch_html(chapter_url, Some(&self.base)).await?;
        parse_pages(&html, chapter_url, &self.base)
    }
}

/// A obra é do Canvas (publicada por criadores, sempre gratuita)?
pub fn is_canvas(url: &Url) -> bool {
    url.path().split('/').any(|s| s == "canvas" || s == "challenge")
}

/// Canvas: o `episode_no` não é a contagem que o leitor vê (o primeiro episódio pode ser o 4),
/// então o primeiro episódio passa a ser o capítulo 1 e os demais mantêm a distância entre eles
/// (episódios novos só aumentam o número, sem mexer nos antigos). Também desmarca "pago":
/// o Canvas não tem Fast Pass nem episódios por moeda.
///
/// Só os números mudam: a `url` de cada episódio continua com o `episode_no` original.
pub fn renumber_canvas(chapters: &mut [ChapterInfo]) {
    let Some(first) = chapters.iter().map(|c| c.number).min() else {
        return;
    };
    let offset = first.value() - 1.0;
    for c in chapters {
        c.locked = false;
        if let Some(n) = ChapterNumber::new(c.number.value() - offset) {
            c.number = n;
        }
    }
}

/// Aceita URL da lista ou de um episódio e devolve a URL da lista sem `page`.
pub fn to_list_url(url: &Url) -> Result<Url, SourceError> {
    let title_no = url
        .query_pairs()
        .find(|(k, _)| k == "title_no")
        .map(|(_, v)| v.into_owned())
        .ok_or_else(|| SourceError::UnsupportedUrl(format!("{url} (falta title_no)")))?;
    let mut out = url.clone();
    if out.path().ends_with("/viewer") {
        // /en/genre/slug/ep-slug/viewer → /en/genre/slug/list
        let segs: Vec<&str> = url.path().trim_matches('/').split('/').collect();
        if segs.len() < 4 {
            return Err(SourceError::UnsupportedUrl(url.to_string()));
        }
        out.set_path(&format!("/{}/list", segs[..segs.len() - 2].join("/")));
    }
    out.set_query(Some(&format!("title_no={title_no}")));
    Ok(out)
}

pub fn parse_list_page(html: &str, url: &Url, now: DateTime<Utc>, with_meta: bool) -> Result<ListPage, SourceError> {
    let doc = Html::parse_document(html);

    let meta_info = if with_meta {
        let title = first_text(&doc, &["h1.subj", ".detail_header h1", "h1"])
            .or_else(|| meta(&doc, "og:title"))
            .ok_or_else(|| SourceError::Parse("webtoons: título não encontrado".into()))?;
        let cover_url = meta(&doc, "og:image").and_then(|s| url.join(&s).ok());
        let kind = first_text(&doc, &["h2.genre", ".detail_header .genre", ".genre"]);
        let header_text = first_text(&doc, &[".detail_header", "#content"]).unwrap_or_default();
        let status = SeriesStatus::from_text(&header_text).or_else(|| {
            first_text(&doc, &[".day_info", ".txt_ico_completed2"]).and_then(|s| SeriesStatus::from_text(&s))
        });
        Some(SeriesInfo {
            source: SourceId::Webtoons,
            url: url.clone(),
            title,
            alt_titles: Vec::new(),
            cover_url,
            status,
            kind,
            chapters: Vec::new(),
        })
    } else {
        None
    };

    let mut items: Vec<ElementRef<'_>> = doc.select(&sel("#_listUl > li")).collect();
    if items.is_empty() {
        // Fallback: qualquer <li> com link para o viewer.
        let viewer = sel(r#"a[href*="/viewer"]"#);
        items = doc
            .select(&sel("li"))
            .filter(|li| li.select(&viewer).next().is_some())
            .collect();
    }

    let link = sel(r#"a[href*="episode_no="]"#);
    let mut episodes = Vec::new();
    for li in items {
        let Some(a) = li.select(&link).next() else { continue };
        let Some(ep_url) = href(a, url) else { continue };
        let Some(number) = li
            .value()
            .attr("data-episode-no")
            .and_then(|s| s.parse().ok())
            .or_else(|| numbers::from_query(&ep_url, "episode_no"))
        else {
            continue;
        };
        // `.subj > span` primeiro: o `.subj` inteiro inclui selos como "BGM".
        let title = [".subj > span", ".subj"]
            .iter()
            .find_map(|css| li.select(&sel(css)).map(text_of).find(|t| !t.is_empty()))
            .or_else(|| a.value().attr("title").map(squash));
        let date_text = li
            .select(&sel(".date"))
            .map(text_of)
            .next()
            .unwrap_or_else(|| text_of(li));
        // Episódios Fast Pass/pagos aparecem com ícones/classes próprios. Só as classes entram na
        // conta: o HTML inteiro incluía o título ("Coincidence" tem "coin") e endereços de imagem.
        let classes = std::iter::once(li.value().attr("class"))
            .chain(li.select(&sel("*")).map(|e| e.value().attr("class")))
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let locked = [
            "fast_pass",
            "fastpass",
            "ico_fp",
            "_btnfp",
            "daily_pass",
            "ico_lock",
            "coin",
        ]
        .iter()
        .any(|m| classes.contains(m));
        episodes.push(ChapterInfo {
            number,
            title,
            url: ep_url,
            released: dates::find_date(&date_text, now),
            locked,
        });
    }

    Ok(ListPage {
        meta: meta_info,
        episodes,
    })
}

pub fn parse_pages(html: &str, chapter_url: &Url, referer: &Url) -> Result<ChapterPages, SourceError> {
    let doc = Html::parse_document(html);
    let mut images: Vec<Url> = doc
        .select(&sel("#_imageList img, ._images"))
        .filter_map(|i| img_src(i, chapter_url))
        .collect();
    if images.is_empty() {
        images = doc
            .select(&sel("img"))
            .filter_map(|i| img_src(i, chapter_url))
            .filter(|u| u.host_str().is_some_and(|h| h.contains("webtoon-phinf")))
            .collect();
    }
    dedup_keep_order(&mut images);
    if images.is_empty() {
        return Err(SourceError::Parse(
            "webtoons: nenhuma imagem no episódio (pode ser pago)".into(),
        ));
    }
    Ok(ChapterPages {
        chapter_url: chapter_url.clone(),
        images,
        referer: referer.clone(),
    })
}

/// Interpreta a resposta da API mobile. Procura, em qualquer nível do JSON,
/// objetos com `episodeNo` (o formato exato pode mudar sem aviso).
pub fn parse_mobile_api(json: &Value, base: &Url, now: DateTime<Utc>) -> Vec<ChapterInfo> {
    fn walk(v: &Value, out: &mut Vec<serde_json::Map<String, Value>>) {
        match v {
            Value::Object(m) if m.contains_key("episodeNo") => out.push(m.clone()),
            Value::Object(m) => m.values().for_each(|x| walk(x, out)),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut items = Vec::new();
    walk(json, &mut items);

    items
        .into_iter()
        .filter_map(|m| {
            let number = ChapterNumber::new(m.get("episodeNo")?.as_f64()?)?;
            let link = m.get("viewerLink").and_then(Value::as_str)?;
            // Links do mobile apontam para m.webtoons.com; o leitor usa o site desktop.
            let mut url = base.join(link).ok()?;
            if url.host_str() == Some("m.webtoons.com") {
                url.set_host(Some("www.webtoons.com")).ok()?;
            }
            let title = m.get("episodeTitle").and_then(Value::as_str).map(squash);
            let released = m
                .get("exposureDateMillis")
                .and_then(Value::as_i64)
                .and_then(DateTime::from_timestamp_millis)
                .map(|d| domain::ReleaseDate::Exact(d.date_naive()))
                .or_else(|| {
                    m.get("displayExposureDate")
                        .and_then(Value::as_str)
                        .and_then(|t| dates::find_date(t, now))
                });
            let locked = m.iter().any(|(k, v)| {
                let k = k.to_lowercase();
                (k.contains("charge") || k.contains("fastpass") || k.contains("dailypass")) && v.as_bool() == Some(true)
            });
            Some(ChapterInfo {
                number,
                title,
                url,
                released,
                locked,
            })
        })
        .collect()
}
