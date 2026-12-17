use std::time::Duration;

use domain::SourceError;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderMap, HeaderValue, REFERER};
use url::Url;

/// User-Agent de um Chrome atual no Windows. Muitos sites recusam clientes "estranhos".
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Resposta bruta, guardada para diagnóstico (o `probe --save` grava `body` em disco).
#[derive(Debug, Clone)]
pub struct Fetched {
    pub final_url: Url,
    pub status: u16,
    pub content_type: Option<String>,
    pub body: String,
}

/// Cliente HTTP compartilhado por todas as fontes. Barato de clonar (usa `Arc` por dentro).
#[derive(Clone)]
pub struct HttpClient {
    inner: reqwest::Client,
}

impl HttpClient {
    pub fn new() -> Result<Self, SourceError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            ),
        );
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));

        let inner = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(headers)
            .cookie_store(true)
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| SourceError::Network(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Busca uma página HTML. Não falha em status != 2xx: devolve o corpo para diagnóstico.
    pub async fn fetch_raw(&self, url: &Url, referer: Option<&Url>) -> Result<Fetched, SourceError> {
        let mut req = self.inner.get(url.clone());
        if let Some(r) = referer {
            req = req.header(REFERER, r.as_str());
        }
        let resp = req.send().await.map_err(|e| SourceError::Network(describe(&e)))?;
        let status = resp.status().as_u16();
        let final_url = resp.url().clone();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = resp.text().await.map_err(|e| SourceError::Network(describe(&e)))?;
        Ok(Fetched {
            final_url,
            status,
            content_type,
            body,
        })
    }

    /// Busca HTML e já converte bloqueios/erros HTTP em `SourceError`.
    pub async fn fetch_html(&self, url: &Url, referer: Option<&Url>) -> Result<String, SourceError> {
        let fetched = self.fetch_raw(url, referer).await?;
        if let Some(reason) = detect_block(fetched.status, &fetched.body) {
            return Err(SourceError::Blocked { reason });
        }
        match fetched.status {
            200..=299 => Ok(fetched.body),
            404 => Err(SourceError::NotFound(url.to_string())),
            status => Err(SourceError::HttpStatus {
                status,
                url: url.to_string(),
            }),
        }
    }

    /// Busca JSON (APIs internas que os próprios sites chamam no navegador).
    pub async fn fetch_json(&self, url: &Url, referer: Option<&Url>) -> Result<serde_json::Value, SourceError> {
        let mut req = self
            .inner
            .get(url.clone())
            .header(ACCEPT, "application/json, text/plain, */*");
        if let Some(r) = referer {
            let origin = r.origin().ascii_serialization();
            req = req.header(REFERER, r.as_str()).header("Origin", origin);
        }
        let resp = req.send().await.map_err(|e| SourceError::Network(describe(&e)))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.map_err(|e| SourceError::Network(describe(&e)))?;
        if let Some(reason) = detect_block(status, &body) {
            return Err(SourceError::Blocked { reason });
        }
        match status {
            200..=299 => serde_json::from_str(&body).map_err(|e| {
                let preview: String = body.chars().take(120).collect();
                SourceError::Parse(format!("resposta não é JSON ({e}): {preview}"))
            }),
            404 => Err(SourceError::NotFound(url.to_string())),
            status => Err(SourceError::HttpStatus {
                status,
                url: url.to_string(),
            }),
        }
    }

    /// Baixa bytes (imagens). Usado pelo `probe pages --download` e, no futuro, pelo cache.
    pub async fn fetch_bytes(
        &self,
        url: &Url,
        referer: Option<&Url>,
    ) -> Result<(u16, Option<String>, Vec<u8>), SourceError> {
        let mut req = self
            .inner
            .get(url.clone())
            .header(ACCEPT, "image/avif,image/webp,image/*,*/*;q=0.8");
        if let Some(r) = referer {
            req = req.header(REFERER, r.as_str());
        }
        let resp = req.send().await.map_err(|e| SourceError::Network(describe(&e)))?;
        let status = resp.status().as_u16();
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = resp.bytes().await.map_err(|e| SourceError::Network(describe(&e)))?;
        Ok((status, ct, bytes.to_vec()))
    }
}

fn describe(e: &reqwest::Error) -> String {
    use std::error::Error as _;
    let mut msg = e.to_string();
    let mut src = e.source();
    while let Some(s) = src {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        src = s.source();
    }
    msg
}

/// Detecta páginas de desafio anti-bot (Cloudflare, DDoS-Guard).
///
/// Devolve `Some(motivo)` se a resposta parece um desafio em vez do conteúdo real.
pub fn detect_block(status: u16, body: &str) -> Option<String> {
    let head: String = body.chars().take(20_000).collect::<String>().to_lowercase();
    let markers = [
        ("cf-chl", "desafio do Cloudflare"),
        ("challenge-platform", "desafio do Cloudflare"),
        ("just a moment...", "desafio do Cloudflare (\"Just a moment\")"),
        ("cf-turnstile", "Cloudflare Turnstile"),
        ("attention required! | cloudflare", "bloqueio do Cloudflare"),
        ("ddos-guard", "DDoS-Guard"),
    ];
    let hit = markers
        .iter()
        .find(|(m, _)| head.contains(m))
        .map(|(_, r)| (*r).to_owned());
    match (status, hit) {
        (_, Some(reason)) if matches!(status, 403 | 429 | 503) || head.len() < 15_000 => Some(reason),
        (403 | 429, None) if head.contains("cloudflare") => Some(format!("HTTP {status} do Cloudflare")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::detect_block;

    #[test]
    fn detects_cloudflare_challenge() {
        let body = "<html><head><title>Just a moment...</title></head><body>cf-chl</body></html>";
        assert!(detect_block(403, body).is_some());
    }

    #[test]
    fn normal_page_passes() {
        let body = format!("<html><body>{}</body></html>", "conteúdo ".repeat(3000));
        assert!(detect_block(200, &body).is_none());
    }
}
