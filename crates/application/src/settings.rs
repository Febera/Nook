//! Configurações globais e troca manual de fonte.

use domain::{AppSettings, ChapterInfo, LibraryEntry, MangaId};

use crate::library::parse_url;
use crate::{AppError, LibraryService};

impl LibraryService {
    pub async fn settings(&self) -> Result<AppSettings, AppError> {
        Ok(self.repo.settings().await?.unwrap_or_default().sanitized())
    }

    pub async fn save_settings(&self, settings: AppSettings) -> Result<AppSettings, AppError> {
        let s = settings.sanitized();
        self.repo.save_settings(&s).await?;
        Ok(s)
    }

    /// Troca a fonte do mangá pela obra desta URL (página da obra ou de um capítulo, em outra
    /// fonte suportada). Lista, capítulos lidos, comick e ajustes do leitor continuam.
    pub async fn switch_source(
        &self,
        id: MangaId,
        raw_url: &str,
    ) -> Result<(LibraryEntry, Vec<ChapterInfo>), AppError> {
        self.get(id).await?;
        let url = parse_url(raw_url)?;
        let series = self.sources.for_url(&url)?.series(&url).await?;
        self.repo.switch_source(id, &series).await?;
        self.fallback_cache.lock().expect("lock da reserva").remove(&id);
        tracing::info!(%id, source = ?series.source, url = %series.url, "fonte trocada");
        self.get(id).await
    }
}

#[cfg(test)]
mod tests {
    use domain::{AppSettings, ReaderMode, ReaderPrefs};

    use crate::testing::{URL, service};

    #[tokio::test]
    async fn global_reader_default_applies_until_manga_overrides() {
        let svc = service(&[1.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        assert_eq!(svc.settings().await.unwrap(), AppSettings::default());

        let global = ReaderPrefs {
            mode: ReaderMode::Infinite,
            zoom: 80,
            ..ReaderPrefs::default()
        };
        svc.save_settings(AppSettings {
            reader: global,
            ..AppSettings::default()
        })
        .await
        .unwrap();
        let r = svc.reader_prefs(e.id).await.unwrap();
        assert_eq!((r.prefs, r.custom), (global, false));

        svc.save_reader_prefs(e.id, Some(ReaderPrefs::default())).await.unwrap();
        assert!(svc.reader_prefs(e.id).await.unwrap().custom);
        let r = svc.save_reader_prefs(e.id, None).await.unwrap();
        assert_eq!(r.prefs, global, "restaurar volta ao padrão global");
    }

    #[tokio::test]
    async fn switch_source_rejects_unsupported_urls() {
        let svc = service(&[1.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        assert_eq!(
            svc.switch_source(e.id, "https://example.com/x")
                .await
                .unwrap_err()
                .code(),
            "unsupported_url"
        );
        let (e2, ch) = svc
            .switch_source(e.id, "https://www.webtoons.com/en/x/list?title_no=2")
            .await
            .unwrap();
        assert_eq!(
            (e2.id, e2.url.as_str(), ch.len()),
            (e.id, "https://www.webtoons.com/en/x/list?title_no=2", 1)
        );
    }
}
