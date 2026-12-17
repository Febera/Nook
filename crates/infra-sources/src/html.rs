//! Utilitários de HTML compartilhados pelos scrapers.

use scraper::{ElementRef, Html, Selector};
use url::Url;

/// Cria um `Selector` em tempo de compilação "quase": os seletores são constantes,
/// então um erro aqui é bug de programação, não do site.
pub fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("seletor CSS inválido '{css}': {e}"))
}

/// Texto do elemento, com espaços normalizados.
pub fn text_of(el: ElementRef<'_>) -> String {
    squash(&el.text().collect::<String>())
}

pub fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Primeiro texto não vazio entre vários seletores (fallbacks).
pub fn first_text(doc: &Html, selectors: &[&str]) -> Option<String> {
    selectors
        .iter()
        .find_map(|css| doc.select(&sel(css)).map(text_of).find(|t| !t.is_empty()))
}

/// Valor de `<meta property=... content=...>` (ou `name=`).
pub fn meta(doc: &Html, key: &str) -> Option<String> {
    let css = format!(r#"meta[property="{key}"], meta[name="{key}"]"#);
    doc.select(&sel(&css))
        .filter_map(|m| m.value().attr("content"))
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Resolve um atributo de imagem considerando lazy-loading (`data-src`, `data-url`...).
pub fn img_src(el: ElementRef<'_>, base: &Url) -> Option<Url> {
    ["data-url", "data-src", "data-lazy-src", "data-original", "src"]
        .iter()
        .filter_map(|a| el.value().attr(a))
        .map(str::trim)
        .find(|s| !s.is_empty() && !s.starts_with("data:"))
        .and_then(|s| base.join(s).ok())
}

pub fn href(el: ElementRef<'_>, base: &Url) -> Option<Url> {
    el.value().attr("href").and_then(|h| base.join(h.trim()).ok())
}

/// Procura um rótulo ("Status", "Type"...) e devolve o texto logo depois dele.
///
/// Funciona para os padrões mais comuns:
/// `<li>Status</li><li>Ongoing</li>`, `<span>Status</span><span>Ongoing</span>`,
/// `<div>Status: Ongoing</div>`.
pub fn labeled_value(doc: &Html, label: &str) -> Option<String> {
    let label_lc = label.to_lowercase();
    let candidates = sel("li, span, div, td, th, dt, p, h3, h4, strong, b");
    for el in doc.select(&candidates) {
        let own = text_of(el);
        let own_lc = own.to_lowercase();
        let bare = own_lc.trim_end_matches(':').trim();
        if bare == label_lc {
            // Valor no próximo elemento irmão.
            if let Some(next) = el.next_siblings().find_map(ElementRef::wrap) {
                let v = text_of(next);
                if !v.is_empty() && v.len() < 120 {
                    return Some(v);
                }
            }
        } else if let Some(rest) = own_lc.strip_prefix(&format!("{label_lc}:")) {
            // "Status: Ongoing" no mesmo elemento (só elementos curtos, para não pegar a página toda).
            if own.len() < 80 && !rest.trim().is_empty() {
                return Some(own[label.len() + 1..].trim().to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labeled_value_sibling_and_inline() {
        let doc = Html::parse_document("<ul><li>Status</li><li> Ongoing </li></ul><div>Type: Manhwa</div>");
        assert_eq!(labeled_value(&doc, "Status").as_deref(), Some("Ongoing"));
        assert_eq!(labeled_value(&doc, "Type").as_deref(), Some("Manhwa"));
        assert_eq!(labeled_value(&doc, "Author"), None);
    }
}
