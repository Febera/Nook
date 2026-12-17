//! Reserva: quando a fonte principal falha ao abrir um capítulo, procura a mesma obra no
//! vortexscans (pelo título e títulos alternativos) e o mesmo capítulo pelo número.
//!
//! O frontend chama isto depois de mostrar o aviso de falha; se também não der, o erro
//! `fallback_unavailable` vira a mensagem de "fonte indisponível".

use std::sync::Arc;

use domain::{ChapterNumber, ChapterPages, MangaId, SeriesInfo, SourceId};

use crate::{AppError, LibraryService};

impl LibraryService {
    pub async fn pages_fallback(&self, id: MangaId, n: ChapterNumber) -> Result<ChapterPages, AppError> {
        let (entry, chapters) = self.get(id).await?;
        let chapter = chapters
            .iter()
            .find(|c| c.number == n)
            .ok_or_else(|| AppError::ChapterNotFound(n.to_string()))?;
        if chapter.locked {
            return Err(AppError::ChapterLocked(n.to_string()));
        }
        if entry.source == SourceId::VortexScans {
            return Err(AppError::FallbackUnavailable(format!(
                "o Vortex Scans já é a fonte desta obra e não respondeu (capítulo {n})"
            )));
        }

        let unavailable = |why: String| AppError::FallbackUnavailable(format!("capítulo {n}: {why}"));

        // Usa a obra já encontrada; se o capítulo não estiver nela, busca de novo (pode ter saído depois).
        let cached = self.fallback_cache.lock().expect("lock da reserva").get(&id).cloned();
        let series = match cached {
            Some(s) if s.chapters.iter().any(|c| c.number == n) => s,
            _ => {
                let mut titles = vec![entry.title.clone()];
                titles.extend(entry.alt_titles.iter().cloned());
                let found = self
                    .sources
                    .get(SourceId::VortexScans)
                    .find_by_title(&titles)
                    .await
                    .map_err(|e| unavailable(format!("o Vortex Scans também falhou ({e})")))?
                    .ok_or_else(|| unavailable("a obra não foi encontrada no Vortex Scans".into()))?;
                let found: Arc<SeriesInfo> = Arc::new(found);
                self.fallback_cache
                    .lock()
                    .expect("lock da reserva")
                    .insert(id, found.clone());
                found
            }
        };

        let alt = series
            .chapters
            .iter()
            .find(|c| c.number == n && !c.locked)
            .ok_or_else(|| unavailable("o Vortex Scans não tem esse capítulo gratuito".into()))?;
        tracing::info!(%id, chapter = %n, url = %alt.url, "reserva: capítulo vindo do vortex");
        self.sources
            .get(SourceId::VortexScans)
            .pages(&alt.url)
            .await
            .map_err(|e| unavailable(format!("o Vortex Scans também falhou ({e})")))
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{FakeSource, URL, sources_and_service};
    use domain::ChapterNumber;

    fn n(v: f64) -> ChapterNumber {
        ChapterNumber::new(v).unwrap()
    }

    #[tokio::test]
    async fn uses_vortex_when_main_source_fails() {
        let (main, vortex, svc) =
            sources_and_service(FakeSource::new(&[1.0, 2.0]), FakeSource::vortex("Teste", &[1.0, 2.0]));
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        main.set_fail(true);
        assert_eq!(svc.pages(e.id, n(2.0)).await.unwrap_err().code(), "source_unavailable");

        let p = svc.pages_fallback(e.id, n(2.0)).await.unwrap();
        assert_eq!(p.images[0].host_str(), Some("cdn.vortexscans.org"));

        // Vortex fora também → erro de indisponibilidade.
        vortex.set_fail(true);
        svc.fallback_cache.lock().unwrap().clear();
        assert_eq!(
            svc.pages_fallback(e.id, n(2.0)).await.unwrap_err().code(),
            "fallback_unavailable"
        );
    }

    #[tokio::test]
    async fn missing_title_or_chapter_is_unavailable() {
        let (_, _, svc) = sources_and_service(
            FakeSource::new(&[1.0, 2.0, 3.0]),
            FakeSource::vortex("Outra obra", &[1.0]),
        );
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        let err = svc.pages_fallback(e.id, n(1.0)).await.unwrap_err();
        assert!(err.to_string().contains("não foi encontrada"), "{err}");

        let (_, _, svc) = sources_and_service(FakeSource::new(&[1.0, 2.0, 3.0]), FakeSource::vortex("Teste", &[1.0]));
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        let err = svc.pages_fallback(e.id, n(3.0)).await.unwrap_err();
        assert!(err.to_string().contains("não tem esse capítulo"), "{err}");
    }
}
