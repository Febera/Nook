use domain::{MangaId, RepoError, SourceError};
use serde::Serialize;
use thiserror::Error;

/// Erro de um caso de uso, já pronto para ir à interface.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("URL inválida: {0}")]
    InvalidUrl(String),

    #[error("mangá {0} não está na biblioteca")]
    NotFound(MangaId),

    #[error("capítulo {0} não existe nesta obra (tente Atualizar)")]
    ChapterNotFound(String),

    #[error("o capítulo {0} é pago na fonte")]
    ChapterLocked(String),

    #[error("fonte indisponível: {0}")]
    FallbackUnavailable(String),

    #[error(transparent)]
    Source(#[from] SourceError),

    #[error(transparent)]
    Repo(#[from] RepoError),
}

impl AppError {
    /// Código estável para a interface decidir o que mostrar.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidUrl(_) => "invalid_url",
            Self::NotFound(_) => "not_found",
            Self::ChapterNotFound(_) => "chapter_not_found",
            Self::ChapterLocked(_) => "chapter_locked",
            Self::FallbackUnavailable(_) => "fallback_unavailable",
            Self::Source(SourceError::UnsupportedUrl(_)) => "unsupported_url",
            Self::Source(SourceError::Blocked { .. }) => "blocked",
            Self::Source(SourceError::Parse(_)) => "parse",
            Self::Source(_) => "source_unavailable",
            Self::Repo(_) => "database",
        }
    }
}

/// Forma serializada do erro (o que o frontend recebe quando um comando falha).
#[derive(Debug, Serialize)]
pub struct ErrorPayload {
    pub code: &'static str,
    pub message: String,
}

impl From<&AppError> for ErrorPayload {
    fn from(e: &AppError) -> Self {
        Self {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ErrorPayload::from(self).serialize(s)
    }
}
