//! Download de imagens (capas e páginas) com o `Referer` que cada CDN exige.
//!
//! O log da etapa 0 mostrou: `webtoon-phinf.pstatic.net` responde 403 sem
//! `Referer: https://www.webtoons.com/`. Os outros hosts aceitam sem, mas mandamos
//! o Referer do site de origem por segurança.

use domain::SourceError;
use url::Url;

use crate::HttpClient;
use crate::sources::demonic;

/// Referer adequado para o host da imagem.
pub fn referer_for(image: &Url) -> Option<Url> {
    let host = image.host_str()?;
    let site = if host.ends_with("pstatic.net") || host.ends_with("webtoons.com") {
        "https://www.webtoons.com/"
    } else if host.ends_with("vortexscans.org") || host.ends_with("wp.com") {
        "https://vortexscans.org/"
    } else if host.ends_with("mangataro.yachts") || host.contains("roliascan") {
        "https://roliascan.com/"
    } else if host.contains("comick") {
        "https://comick.dev/"
    } else if ["demoniclibs", "librarydm", "mangareadon", "readermc", "demonicscans"]
        .iter()
        .any(|h| host.contains(h))
    {
        "https://demonicscans.org/"
    } else {
        return None;
    };
    Url::parse(site).ok()
}

/// Imagem baixada: bytes + `Content-Type` informado pelo servidor (se houver).
pub struct Downloaded {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// Baixa a imagem; se falhar e houver host alternativo (demonic), tenta nele.
pub async fn download(http: &HttpClient, url: &Url) -> Result<Downloaded, SourceError> {
    match try_once(http, url).await {
        Ok(d) => Ok(d),
        Err(first) => match demonic::alternate_image_url(url) {
            Some(alt) => try_once(http, &alt).await.map_err(|_| first),
            None => Err(first),
        },
    }
}

async fn try_once(http: &HttpClient, url: &Url) -> Result<Downloaded, SourceError> {
    let referer = referer_for(url);
    let (status, content_type, bytes) = http.fetch_bytes(url, referer.as_ref()).await?;
    let looks_like_html = content_type.as_deref().is_some_and(|c| c.starts_with("text/"));
    match status {
        200..=299 if !bytes.is_empty() && !looks_like_html => Ok(Downloaded { bytes, content_type }),
        200..=299 => Err(SourceError::Parse(format!("resposta não é imagem: {url}"))),
        404 => Err(SourceError::NotFound(url.to_string())),
        status => Err(SourceError::HttpStatus {
            status,
            url: url.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn referers() {
        let r = |s: &str| referer_for(&Url::parse(s).unwrap()).map(|u| u.to_string());
        assert_eq!(
            r("https://webtoon-phinf.pstatic.net/a.jpg").as_deref(),
            Some("https://www.webtoons.com/")
        );
        assert_eq!(
            r("https://storage.vortexscans.org/x.webp").as_deref(),
            Some("https://vortexscans.org/")
        );
        assert_eq!(
            r("https://meo.comick.pictures/x.jpg").as_deref(),
            Some("https://comick.dev/")
        );
        assert_eq!(
            r("https://mangareadon.org/x/1.jpg").as_deref(),
            Some("https://demonicscans.org/")
        );
        assert_eq!(
            r("https://mangataro.yachts/storage/chapters/aa/001.webp").as_deref(),
            Some("https://roliascan.com/")
        );
        assert_eq!(r("https://example.com/x.jpg"), None);
    }
}
