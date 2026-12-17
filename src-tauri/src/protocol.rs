//! Protocolo `mangaimg`: o frontend pede `convertFileSrc(urlDaImagem, "mangaimg")`
//! (no Windows vira `http://mangaimg.localhost/<url codificada>`), e aqui a imagem sai
//! do cache em disco ou é baixada com o Referer certo. O WebView nunca fala com os CDNs.

use std::borrow::Cow;

use domain::{ImageStore, SourceError};
use percent_encoding::percent_decode_str;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager, Runtime, UriSchemeResponder};
use url::Url;

use crate::state::AppState;

pub const SCHEME: &str = "mangaimg";

pub fn handle<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>, responder: UriSchemeResponder) {
    let Some(url) = target_url(request.uri().path()) else {
        responder.respond(error(StatusCode::BAD_REQUEST, "URL de imagem inválida"));
        return;
    };
    let Some(state) = app.try_state::<AppState>() else {
        responder.respond(error(StatusCode::SERVICE_UNAVAILABLE, "app ainda iniciando"));
        return;
    };
    let images = state.images.clone();
    tauri::async_runtime::spawn(async move {
        let response = match images.get(&url).await {
            Ok(img) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, img.mime)
                .header(header::CACHE_CONTROL, "max-age=86400")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(img.bytes)
                .unwrap_or_else(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "falha ao montar resposta")),
            Err(e) => {
                tracing::warn!(%url, error = %e, "imagem indisponível");
                let status = match e {
                    SourceError::NotFound(_) => StatusCode::NOT_FOUND,
                    _ => StatusCode::BAD_GATEWAY,
                };
                error(status, &e.to_string())
            }
        };
        responder.respond(response);
    });
}

/// `/https%3A%2F%2Fhost%2Fimg.jpg` → `https://host/img.jpg` (só http/https).
fn target_url(path: &str) -> Option<Url> {
    let decoded: Cow<'_, str> = percent_decode_str(path.trim_start_matches('/')).decode_utf8().ok()?;
    Url::parse(&decoded)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}

fn error(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    let mut r = Response::new(msg.as_bytes().to_vec());
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::target_url;

    #[test]
    fn decodes_encoded_urls() {
        let u = target_url("/https%3A%2F%2Fcdn.example%2Fa%20b.jpg%3Fx%3D1").unwrap();
        assert_eq!(u.as_str(), "https://cdn.example/a%20b.jpg?x=1");
        assert!(target_url("/file%3A%2F%2F%2Fetc%2Fpasswd").is_none());
        assert!(target_url("/lixo").is_none());
    }
}
