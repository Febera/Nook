use thiserror::Error;

/// Erros que qualquer fonte (scraper) pode devolver.
///
/// A distinção importa para a interface: `Blocked` e `Unavailable` disparam a
/// reserva (vortexscans); `Parse` indica que o site mudou o HTML.
#[derive(Debug, Error)]
pub enum SourceError {
    #[error("URL não pertence a nenhuma fonte suportada: {0}")]
    UnsupportedUrl(String),

    #[error("falha de rede: {0}")]
    Network(String),

    #[error("o site respondeu HTTP {status} para {url}")]
    HttpStatus { status: u16, url: String },

    #[error("acesso bloqueado pelo site ({reason})")]
    Blocked { reason: String },

    #[error("não encontrado: {0}")]
    NotFound(String),

    #[error("o HTML mudou ou não tem o esperado: {0}")]
    Parse(String),
}

impl SourceError {
    /// Falhas em que vale a pena tentar outra fonte.
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::HttpStatus { .. } | Self::Blocked { .. } | Self::Parse(_)
        )
    }
}

/// Falha do repositório (banco local).
#[derive(Debug, Error)]
#[error("erro no banco local: {0}")]
pub struct RepoError(pub String);
