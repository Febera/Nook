//! comick.dev: imagens de fundo e avaliação, por scraping.
//!
//! **Experimental na etapa 0.** O HTML inicial do comick.dev parece vir quase vazio
//! ("Loading") e ser preenchido por JavaScript. Este adaptador tenta, em ordem:
//!
//! 1. JSON embutido (`__NEXT_DATA__`, `self.__next_f.push(...)`, `application/ld+json`);
//! 2. tags `<img>` e `<meta>` do HTML;
//! 3. links `/comic/{slug}` na página de busca.
//!
//! Se nada disso funcionar na sua máquina, o `probe inspect` mostra o que veio no
//! HTML e a etapa 1 passa a usar uma WebView oculta do Tauri (plano B aprovado).

use std::sync::LazyLock;

use async_trait::async_trait;
use domain::{ComickMeta, MetadataProvider, SourceError};
use regex::Regex;
use scraper::Html;
use serde_json::Value;
use url::Url;

use crate::HttpClient;
use crate::html::{href, img_src, meta, sel, text_of};
use crate::title_match;

/// Hosts de imagem conhecidos do comick (antigo e atual).
const IMAGE_HOST_HINTS: [&str; 3] = ["comick.pictures", "comick.dev", "comick.art"];

static RATING_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{1,2}(?:\.\d{1,2})?)\s*(?:/\s*10)?\s*\(?\s*([\d,.]+)\s*(?:votes?|ratings?)").unwrap()
});

pub struct Comick {
    http: HttpClient,
    base: Url,
    api: Url,
}

impl Comick {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base: Url::parse("https://comick.dev/").expect("URL fixa válida"),
            api: Url::parse("https://api.comick.dev/").expect("URL fixa válida"),
        }
    }

    /// Página de busca do site (HTML; os resultados são montados por JavaScript).
    pub fn search_url(&self, title: &str) -> Url {
        let mut u = self.base.join("search").expect("caminho fixo");
        u.query_pairs_mut().append_pair("q", title);
        u
    }

    /// Endpoint de busca (confirmado: `v1.0/search/` responde JSON com slug, títulos e nota).
    pub fn search_api_urls(&self, title: &str) -> Vec<Url> {
        ["v1.0/search/"]
            .iter()
            .filter_map(|p| self.api.join(p).ok())
            .map(|mut u| {
                u.query_pairs_mut()
                    .append_pair("q", title)
                    .append_pair("limit", "15")
                    .append_pair("page", "1");
                u
            })
            .collect()
    }

    /// Endpoints candidatos para os dados de uma obra.
    pub fn comic_api_urls(&self, slug: &str) -> Vec<Url> {
        [
            format!("comic/{slug}/"),
            format!("comic/{slug}"),
            format!("v1.0/comic/{slug}"),
        ]
        .iter()
        .filter_map(|p| self.api.join(p).ok())
        .collect()
    }

    /// Lista de capas da seção "Covers" (confirmado: `comic/{slug}/covers`; pelo `hid` dá 404).
    pub fn covers_api_urls(&self, slug: &str) -> Vec<Url> {
        self.api.join(&format!("comic/{slug}/covers")).into_iter().collect()
    }

    pub fn comic_page_url(&self, slug: &str) -> Url {
        self.base.join(&format!("comic/{slug}")).expect("caminho fixo")
    }
}

/// Um resultado de busca do comick.
#[derive(Debug, Clone, PartialEq)]
pub struct ComickHit {
    pub url: Url,
    /// Seguidores (ou votos): desempata títulos iguais em favor da obra mais conhecida.
    pub popularity: u64,
}

fn slug_of(url: &Url) -> Option<String> {
    let segs: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["comic", slug, ..] => Some((*slug).to_owned()),
        _ => None,
    }
}

#[async_trait]
impl MetadataProvider for Comick {
    async fn metadata(&self, url: &Url) -> Result<ComickMeta, SourceError> {
        let mut out = ComickMeta {
            url: Some(url.clone()),
            ..ComickMeta::default()
        };

        // 1) API JSON
        if let Some(slug) = slug_of(url) {
            for api in self.comic_api_urls(&slug) {
                match self.http.fetch_json(&api, Some(&self.base)).await {
                    Ok(json) => {
                        merge_from_json(&json, &mut out);
                        if out.title.is_none() {
                            out.title = find_str(&json, "title");
                        }
                        break;
                    }
                    Err(e) => tracing::debug!(%api, error = %e, "comick: endpoint falhou"),
                }
            }
        }

        // 2) HTML da página (completa o que faltou)
        if out.rating.is_none() || out.gallery.len() <= 1 {
            let html = self.http.fetch_html(url, Some(&self.base)).await?;
            let page = parse_comic_page(&html, url);
            out.title = out.title.or(page.title);
            out.rating = out.rating.or(page.rating);
            out.rating_count = out.rating_count.or(page.rating_count);
            out.cover_url = out.cover_url.or(page.cover_url);
            for g in page.gallery {
                if !out.gallery.contains(&g) {
                    out.gallery.push(g);
                }
            }
        }
        // 3) Lista completa de capas (fundo borrado). Falhar aqui não é erro: fica a capa principal.
        if out.gallery.len() <= 1
            && let Some(slug) = slug_of(url)
        {
            for api in self.covers_api_urls(&slug) {
                match self.http.fetch_json(&api, Some(&self.base)).await {
                    Ok(json) => {
                        let covers = parse_covers_json(&json);
                        if !covers.is_empty() {
                            for c in covers {
                                if !out.gallery.contains(&c) {
                                    out.gallery.push(c);
                                }
                            }
                            break;
                        }
                    }
                    Err(e) => tracing::debug!(%api, error = %e, "comick: capas indisponíveis"),
                }
            }
        }
        if out.cover_url.is_none() {
            out.cover_url = out.gallery.first().cloned();
        }
        Ok(out)
    }

    async fn find_by_title(&self, titles: &[String]) -> Result<Option<Url>, SourceError> {
        let mut last_err = None;
        for title in titles.iter().take(3) {
            let mut candidates = Vec::new();
            for api in self.search_api_urls(title) {
                match self.http.fetch_json(&api, Some(&self.base)).await {
                    Ok(json) => {
                        collect_comics_from_json(&json, &self.base, &mut candidates);
                        break;
                    }
                    Err(e) => {
                        tracing::debug!(%api, error = %e, "comick: busca falhou");
                        last_err = Some(e);
                    }
                }
            }
            if candidates.is_empty() {
                let search = self.search_url(title);
                if let Ok(html) = self.http.fetch_html(&search, Some(&self.base)).await {
                    candidates = parse_search(&html, &search);
                }
            }
            if let Some((hit, _)) = title_match::pick_best_by(titles, &candidates, |h| h.popularity) {
                return Ok(Some(hit.url.clone()));
            }
        }
        last_err.map_or(Ok(None), Err)
    }
}

fn find_str(v: &Value, key: &str) -> Option<String> {
    match v {
        Value::Object(m) => m
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| m.values().find_map(|x| find_str(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find_str(x, key)),
        _ => None,
    }
}

/// Extrai o que der da página de uma obra. Nunca falha: campos ausentes ficam `None`/vazios.
pub fn parse_comic_page(html: &str, url: &Url) -> ComickMeta {
    let doc = Html::parse_document(html);
    let mut out = ComickMeta {
        url: Some(url.clone()),
        ..ComickMeta::default()
    };
    let jsons = embedded_json(html);

    // 1) Objeto principal da obra: o que tem `slug` igual ao da URL e dados de nota.
    //    A página também traz recomendações e obras relacionadas com os mesmos campos,
    //    então não dá para pegar "o primeiro rating que aparecer".
    if let Some(main) = slug_of(url).and_then(|slug| jsons.iter().find_map(|j| find_main_comic(j, &slug))) {
        apply_main_comic(main, &mut out);
    }

    if out.title.is_none() {
        out.title = meta(&doc, "og:title").map(|t| clean_title(&t));
    }
    if out.cover_url.is_none() {
        out.cover_url = meta(&doc, "og:image")
            .and_then(|s| url.join(&s).ok())
            .filter(|u| !u.path().contains("/og/") && !u.path().contains("opengraph-image"));
    }

    // 2) Sem o objeto principal: varredura genérica (formato antigo / outra estrutura).
    if out.rating.is_none() && out.gallery.is_empty() {
        for json in &jsons {
            merge_from_json(json, &mut out);
        }
        for img in doc.select(&sel("img")).filter_map(|i| img_src(i, url)) {
            if IMAGE_HOST_HINTS
                .iter()
                .any(|h| img.host_str().is_some_and(|x| x.contains(h)))
                && !out.gallery.contains(&img)
            {
                out.gallery.push(img);
            }
        }
    }

    // 3) Nota em texto ("9.1 (1,234 votes)")
    if out.rating.is_none() {
        let body_text = doc.select(&sel("body")).map(text_of).next().unwrap_or_default();
        if let Some(c) = RATING_TEXT.captures(&body_text) {
            out.rating = c[1].parse().ok();
            out.rating_count = c[2].replace([',', '.'], "").parse().ok();
        }
    }
    out
}

/// "Solo Leveling (Book Version) | ComicK" → "Solo Leveling (Book Version)"
fn clean_title(t: &str) -> String {
    [" | ComicK", " - ComicK", " | Comick", " - Comick"]
        .iter()
        .find_map(|suffix| t.strip_suffix(suffix))
        .unwrap_or(t)
        .trim()
        .to_owned()
}

/// `hid` (id curto) da obra da página: usado pelos endpoints de capas.
pub fn main_comic_hid(html: &str, url: &Url) -> Option<String> {
    let slug = slug_of(url)?;
    embedded_json(html)
        .iter()
        .find_map(|j| find_main_comic(j, &slug).and_then(|m| m.get("hid")?.as_str().map(str::to_owned)))
}

/// Capas da resposta de `comic/{id}/covers` (ou qualquer JSON com `md_covers`/`b2key`).
pub fn parse_covers_json(v: &Value) -> Vec<Url> {
    fn walk(v: &Value, out: &mut Vec<Url>) {
        match v {
            Value::Object(m) if m.contains_key("b2key") => {
                if let Some(u) = image_from_json(v)
                    && !out.contains(&u)
                {
                    out.push(u);
                }
            }
            Value::Object(m) => m.values().for_each(|x| walk(x, out)),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(v, &mut out);
    out
}

fn find_main_comic<'a>(v: &'a Value, slug: &str) -> Option<&'a serde_json::Map<String, Value>> {
    match v {
        Value::Object(m) => {
            let is_main = m.get("slug").and_then(Value::as_str) == Some(slug)
                && (m.contains_key("bayesian_rating") || m.contains_key("rating_count"));
            if is_main {
                Some(m)
            } else {
                m.values().find_map(|x| find_main_comic(x, slug))
            }
        }
        Value::Array(a) => a.iter().find_map(|x| find_main_comic(x, slug)),
        _ => None,
    }
}

fn apply_main_comic(m: &serde_json::Map<String, Value>, out: &mut ComickMeta) {
    out.title = m.get("title").and_then(Value::as_str).map(str::to_owned);
    // O comick exibe a nota ponderada (bayesiana); a média simples fica de reserva.
    out.rating = m
        .get("bayesian_rating")
        .and_then(as_f32)
        .or_else(|| m.get("rating").and_then(as_f32));
    out.rating_count = m.get("rating_count").and_then(as_f32).map(|f| f as u32);
    if let Some(Value::Array(covers)) = m.get("md_covers") {
        // A capa principal (is_primary) primeiro.
        let mut covers: Vec<&Value> = covers.iter().collect();
        covers.sort_by_key(|c| c.get("is_primary").and_then(Value::as_bool) != Some(true));
        for c in covers {
            if let Some(u) = image_from_json(c)
                && !out.gallery.contains(&u)
            {
                out.gallery.push(u);
            }
        }
    }
    out.cover_url = out.gallery.first().cloned();
}

/// Popularidade para desempate entre candidatos com o mesmo título.
fn popularity(m: &serde_json::Map<String, Value>) -> u64 {
    ["user_follow_count", "follow_count", "rating_count"]
        .iter()
        .find_map(|k| m.get(*k).and_then(Value::as_u64))
        .unwrap_or(0)
}

/// Candidatos da página de busca: (títulos, URL da obra).
pub fn parse_search(html: &str, base: &Url) -> Vec<(Vec<String>, ComickHit)> {
    let doc = Html::parse_document(html);
    let mut out: Vec<(Vec<String>, ComickHit)> = Vec::new();
    for a in doc.select(&sel(r#"a[href*="/comic/"]"#)) {
        let Some(u) = href(a, base) else { continue };
        let title = a.value().attr("title").map(str::to_owned).unwrap_or_else(|| text_of(a));
        if title.is_empty() || out.iter().any(|(_, x)| x.url == u) {
            continue;
        }
        out.push((vec![title], ComickHit { url: u, popularity: 0 }));
    }
    // Resultados que só existem no JSON embutido
    for json in embedded_json(html) {
        collect_comics_from_json(&json, base, &mut out);
    }
    out
}

/// Todos os blocos JSON que conseguimos achar no HTML.
pub fn embedded_json(html: &str) -> Vec<Value> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for s in doc.select(&sel(
        r#"script#__NEXT_DATA__, script[type="application/ld+json"], script[type="application/json"]"#,
    )) {
        if let Ok(v) = serde_json::from_str::<Value>(&s.text().collect::<String>()) {
            out.push(v);
        }
    }
    // Next.js App Router: self.__next_f.push([1,"..."]) — ver `parse_rsc_stream`.
    static NEXT_F: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"self\.__next_f\.push\(\[1,\s*"((?:[^"\\]|\\.)*)"\]\)"#).unwrap());
    let stream: String = NEXT_F
        .captures_iter(html)
        .filter_map(|c| serde_json::from_str::<String>(&format!("\"{}\"", &c[1])).ok())
        .collect();
    out.extend(parse_rsc_stream(&stream));
    out
}

/// Lê o stream "flight" do React Server Components (o que o Next.js embute na página).
///
/// Cada registro é `id:payload\n`, exceto os de texto, `id:T<tamanho hex>,<texto>`, que
/// não terminam em quebra de linha: o próximo registro começa logo após `tamanho` bytes.
/// Ignorar isso "cola" o registro seguinte ao texto e o JSON dele se perde.
pub fn parse_rsc_stream(stream: &str) -> Vec<Value> {
    let b = stream.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(colon) = b[i..].iter().position(|&c| c == b':').map(|p| i + p) else {
            break;
        };
        i = colon + 1;
        if b.get(i) == Some(&b'T') {
            let Some(comma) = b[i..].iter().position(|&c| c == b',').map(|p| i + p) else {
                break;
            };
            let len = std::str::from_utf8(&b[i + 1..comma])
                .ok()
                .and_then(|h| usize::from_str_radix(h, 16).ok());
            let Some(len) = len else {
                i = comma + 1;
                continue;
            };
            let end = (comma + 1 + len).min(b.len());
            if let Ok(v) = serde_json::from_slice::<Value>(&b[comma + 1..end]) {
                out.push(v);
            }
            i = end;
            continue;
        }
        let end = b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| i + p);
        let mut payload = &b[i..end];
        // Registros com prefixo de tipo ("I[...]", "HL[...]"): descarta as letras.
        while payload.first().is_some_and(u8::is_ascii_alphabetic) {
            payload = &payload[1..];
        }
        if let Ok(v) = serde_json::from_slice::<Value>(payload) {
            out.push(v);
        }
        i = end + 1;
    }
    out
}

/// Percorre o JSON procurando chaves conhecidas do comick (antigo e atual).
fn merge_from_json(v: &Value, out: &mut ComickMeta) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                match k.as_str() {
                    "bayesian_rating" | "rating" | "average_rating" if out.rating.is_none() => {
                        out.rating = as_f32(val);
                    }
                    "rating_count" | "ratings_count" | "vote_count" if out.rating_count.is_none() => {
                        out.rating_count = as_f32(val).map(|f| f as u32);
                    }
                    "md_covers" | "covers" | "photos" | "images" | "gallery" | "art" | "artworks" | "md_images" => {
                        if let Value::Array(items) = val {
                            for item in items {
                                if let Some(u) = image_from_json(item)
                                    && !out.gallery.contains(&u)
                                {
                                    out.gallery.push(u);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                merge_from_json(val, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|i| merge_from_json(i, out)),
        _ => {}
    }
}

fn collect_comics_from_json(v: &Value, base: &Url, out: &mut Vec<(Vec<String>, ComickHit)>) {
    match v {
        Value::Object(map) => {
            if let (Some(Value::String(slug)), Some(Value::String(title))) = (map.get("slug"), map.get("title"))
                && let Ok(u) = base.join(&format!("comic/{slug}"))
            {
                let mut titles = vec![title.clone()];
                if let Some(Value::Array(alts)) = map.get("md_titles") {
                    titles.extend(alts.iter().filter_map(|a| a.get("title")?.as_str().map(str::to_owned)));
                }
                if !out.iter().any(|(_, x)| x.url == u) {
                    out.push((
                        titles,
                        ComickHit {
                            url: u,
                            popularity: popularity(map),
                        },
                    ));
                }
            }
            map.values().for_each(|x| collect_comics_from_json(x, base, out));
        }
        Value::Array(items) => items.iter().for_each(|i| collect_comics_from_json(i, base, out)),
        _ => {}
    }
}

fn image_from_json(v: &Value) -> Option<Url> {
    match v {
        Value::String(s) => Url::parse(s).ok(),
        Value::Object(m) => {
            if let Some(k) = m.get("b2key").and_then(Value::as_str) {
                return Url::parse(&format!("https://meo.comick.pictures/{k}")).ok();
            }
            for key in ["url", "src", "image"] {
                if let Some(u) = m.get(key).and_then(Value::as_str).and_then(|s| Url::parse(s).ok()) {
                    return Some(u);
                }
            }
            // Formato antigo do comick: { "b2key": "abc.jpg" } em meo.comick.pictures
            m.get("b2key")
                .and_then(Value::as_str)
                .and_then(|k| Url::parse(&format!("https://meo.comick.pictures/{k}")).ok())
        }
        _ => None,
    }
}

fn as_f32(v: &Value) -> Option<f32> {
    #[allow(clippy::cast_possible_truncation)]
    match v {
        Value::Number(n) => n.as_f64().map(|f| f as f32),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_next_data() {
        let html = r#"<html><head><meta property="og:title" content="Solo Leveling - ComicK"></head><body>
        <script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"comic":{"title":"Solo Leveling","bayesian_rating":"8.95","rating_count":1234,
        "md_covers":[{"b2key":"abc.jpg"},{"b2key":"def.png"}]}}}}
        </script></body></html>"#;
        let url = Url::parse("https://comick.dev/comic/solo-leveling").unwrap();
        let m = parse_comic_page(html, &url);
        assert_eq!(m.title.as_deref(), Some("Solo Leveling"));
        assert_eq!(m.rating, Some(8.95));
        assert_eq!(m.rating_count, Some(1234));
        assert_eq!(m.gallery.len(), 2);
    }

    #[test]
    fn rsc_text_record_does_not_swallow_next_record() {
        // "1:T5,hello" ocupa 5 bytes e o registro "2:" vem colado, sem quebra de linha.
        let stream = "1:T5,hello2:{\"slug\":\"x\",\"bayesian_rating\":\"7.5\"}\n3:I[\"chunk\"]\n";
        let values = parse_rsc_stream(stream);
        assert!(
            values
                .iter()
                .any(|v| v.get("slug").and_then(Value::as_str) == Some("x"))
        );
        assert_eq!(values.len(), 2);
    }

    #[test]
    fn search_from_links_and_json() {
        let html = r#"<a href="/comic/solo-leveling" title="Solo Leveling">x</a>
        <script id="__NEXT_DATA__" type="application/json">{"r":[{"slug":"tbate","title":"The Beginning After the End"}]}</script>"#;
        let base = Url::parse("https://comick.dev/search?q=x").unwrap();
        let c = parse_search(html, &base);
        assert_eq!(c.len(), 2);
    }
}
