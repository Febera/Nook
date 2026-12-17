use std::sync::Arc;

use domain::{ChapterInfo, LibraryEntry, LibraryRepository, MangaId, MetadataProvider, ReadingList, SourceResolver};
use url::Url;

use crate::AppError;

/// Biblioteca: adicionar por URL, listar, abrir, atualizar e remover.
pub struct LibraryService {
    pub(crate) sources: Arc<dyn SourceResolver>,
    pub(crate) repo: Arc<dyn LibraryRepository>,
    pub(crate) meta: Arc<dyn MetadataProvider>,
    /// Obra encontrada na reserva (vortex) por mangá, para não buscar de novo a cada capítulo.
    pub(crate) fallback_cache: std::sync::Mutex<std::collections::HashMap<MangaId, Arc<domain::SeriesInfo>>>,
}

impl LibraryService {
    pub fn new(
        sources: Arc<dyn SourceResolver>,
        repo: Arc<dyn LibraryRepository>,
        meta: Arc<dyn MetadataProvider>,
    ) -> Self {
        Self {
            sources,
            repo,
            meta,
            fallback_cache: std::sync::Mutex::default(),
        }
    }

    /// Adiciona pela URL da obra **ou de um capítulo**. Se já existir, só atualiza.
    pub async fn add_by_url(&self, raw: &str) -> Result<(LibraryEntry, Vec<ChapterInfo>), AppError> {
        let url = parse_url(raw)?;
        let source = self.sources.for_url(&url)?;
        let series = source.series(&url).await?;
        let id = self.repo.upsert_series(&series).await?;
        tracing::info!(%id, title = %series.title, chapters = series.chapters.len(), "mangá adicionado/atualizado");
        self.get(id).await
    }

    pub async fn list(&self) -> Result<Vec<LibraryEntry>, AppError> {
        Ok(self.repo.list().await?)
    }

    pub async fn get(&self, id: MangaId) -> Result<(LibraryEntry, Vec<ChapterInfo>), AppError> {
        self.repo.get(id).await?.ok_or(AppError::NotFound(id))
    }

    /// Busca de novo a lista de capítulos na fonte.
    pub async fn refresh(&self, id: MangaId) -> Result<(LibraryEntry, Vec<ChapterInfo>), AppError> {
        let (entry, _) = self.get(id).await?;
        let series = self.sources.get(entry.source).series(&entry.url).await?;
        self.repo.upsert_series(&series).await?;
        self.get(id).await
    }

    pub async fn remove(&self, id: MangaId) -> Result<(), AppError> {
        Ok(self.repo.remove(id).await?)
    }

    /// Usuário clicou no mangá (abriu a página da obra).
    pub async fn mark_viewed(&self, id: MangaId) -> Result<(), AppError> {
        self.get(id).await?;
        Ok(self.repo.mark_viewed(id).await?)
    }

    /// Escolha manual de lista (as automáticas "Lendo"/"Acompanhando" chegam com o leitor).
    pub async fn set_list(&self, id: MangaId, list: ReadingList) -> Result<(), AppError> {
        self.get(id).await?;
        Ok(self.repo.set_list(id, list).await?)
    }
}

/// Aceita URL com espaços em volta e sem `https://`.
pub(crate) fn parse_url(raw: &str) -> Result<Url, AppError> {
    let s = raw.trim();
    let with_scheme = if s.starts_with("http://") || s.starts_with("https://") {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    Url::parse(&with_scheme)
        .ok()
        .filter(|u| u.host_str().is_some_and(|h| h.contains('.')))
        .ok_or_else(|| AppError::InvalidUrl(s.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::service;

    #[tokio::test]
    async fn adds_lists_and_dedupes() {
        let svc = service(&[1.0]);
        let (e, chapters) = svc
            .add_by_url("  www.webtoons.com/en/x/list?title_no=1 ")
            .await
            .unwrap();
        assert_eq!(e.title, "Teste");
        assert_eq!(chapters.len(), 1);
        svc.add_by_url("https://www.webtoons.com/en/x/list?title_no=1")
            .await
            .unwrap();
        assert_eq!(svc.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn rejects_bad_and_unsupported_urls() {
        let svc = service(&[1.0]);
        assert_eq!(svc.add_by_url("não é url").await.unwrap_err().code(), "invalid_url");
        assert_eq!(
            svc.add_by_url("https://example.com/x").await.unwrap_err().code(),
            "unsupported_url"
        );
    }

    #[tokio::test]
    async fn remove_then_get_is_not_found() {
        let svc = service(&[1.0]);
        let (e, _) = svc
            .add_by_url("https://www.webtoons.com/en/x/list?title_no=1")
            .await
            .unwrap();
        svc.remove(e.id).await.unwrap();
        assert_eq!(svc.get(e.id).await.unwrap_err().code(), "not_found");
    }

    #[tokio::test]
    async fn set_list_changes_entry() {
        let svc = service(&[1.0]);
        let (e, _) = svc
            .add_by_url("https://www.webtoons.com/en/x/list?title_no=1")
            .await
            .unwrap();
        svc.set_list(e.id, ReadingList::Dropped).await.unwrap();
        assert_eq!(svc.get(e.id).await.unwrap().0.list, ReadingList::Dropped);
        assert_eq!(
            svc.set_list(MangaId(99), ReadingList::Dropped)
                .await
                .unwrap_err()
                .code(),
            "not_found"
        );
    }
}
