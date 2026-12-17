//! Vínculo com o comick.dev: fundo borrado, nota e votos.
//!
//! - Primeira abertura: procura pelo título (e títulos alternativos) e guarda o resultado,
//!   inclusive "não achei", para não repetir a busca toda vez.
//! - Os dados ficam válidos por [`COMICK_TTL`]; depois disso são buscados de novo.
//! - "Corrigir vínculo": o usuário cola a URL certa; vira manual e nunca é trocado sozinho.
//! - Sem rede: devolve o que estiver guardado, mesmo vencido.

use chrono::{Duration, Utc};
use domain::{ComickLink, ComickMeta, MangaId};
use url::Url;

use crate::library::parse_url;
use crate::{AppError, LibraryService};

pub const COMICK_TTL_DAYS: i64 = 7;

impl LibraryService {
    /// Metadados do comick para a página do mangá. `None` = obra não encontrada no comick.
    pub async fn comick(&self, id: MangaId, force: bool) -> Result<Option<ComickMeta>, AppError> {
        let (entry, _) = self.get(id).await?;
        let cached = self.repo.comick_link(id).await?;

        if let Some(c) = &cached
            && !force
            && Utc::now() - c.fetched_at < Duration::days(COMICK_TTL_DAYS)
        {
            return Ok(c.meta.url.is_some().then(|| c.meta.clone()));
        }

        let manual = cached.as_ref().is_some_and(|c| c.manual);
        let known_url = cached.as_ref().and_then(|c| c.meta.url.clone());

        let fetched = async {
            let url = match known_url {
                Some(u) => Some(u),
                None if manual => None, // usuário desfez o vínculo: não procurar
                None => {
                    let mut titles = vec![entry.title.clone()];
                    titles.extend(entry.alt_titles.iter().cloned());
                    self.meta.find_by_title(&titles).await?
                }
            };
            match url {
                Some(u) => self.meta.metadata(&u).await.map(Some),
                None => Ok(None),
            }
        }
        .await;

        match fetched {
            Ok(meta) => {
                let link = ComickLink {
                    meta: meta.clone().unwrap_or_default(),
                    manual,
                    fetched_at: Utc::now(),
                };
                self.repo.save_comick_link(id, &link).await?;
                tracing::info!(%id, found = meta.is_some(), "comick: vínculo atualizado");
                Ok(meta)
            }
            Err(e) => match cached {
                Some(c) => {
                    tracing::warn!(%id, error = %e, "comick indisponível; usando dados guardados");
                    Ok(c.meta.url.is_some().then_some(c.meta))
                }
                None => Err(e.into()),
            },
        }
    }

    /// "Corrigir vínculo": usa a URL do comick colada pelo usuário.
    pub async fn link_comick(&self, id: MangaId, raw_url: &str) -> Result<ComickMeta, AppError> {
        self.get(id).await?;
        let url = comick_url(raw_url)?;
        let meta = self.meta.metadata(&url).await?;
        let link = ComickLink {
            meta: meta.clone(),
            manual: true,
            fetched_at: Utc::now(),
        };
        self.repo.save_comick_link(id, &link).await?;
        Ok(meta)
    }
}

/// Aceita só páginas de obra do comick (`comick.dev/comic/<slug>`, com ou sem `https://`).
fn comick_url(raw: &str) -> Result<Url, AppError> {
    let url = parse_url(raw)?;
    let host_ok = url
        .host_str()
        .is_some_and(|h| h == "comick.dev" || h.ends_with(".comick.dev") || h.contains("comick"));
    let path_ok = url.path().starts_with("/comic/") && url.path().len() > "/comic/".len();
    if host_ok && path_ok {
        Ok(url)
    } else {
        Err(AppError::InvalidUrl(format!(
            "{raw} (esperado algo como https://comick.dev/comic/nome-da-obra)"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use domain::{
        ChapterInfo, ChapterSource, LibraryEntry, LibraryRepository, MetadataProvider, ReadingList, RepoError,
        SeriesInfo, SourceError, SourceId, SourceResolver,
    };

    #[derive(Default)]
    struct FakeMeta {
        searches: AtomicUsize,
        offline: std::sync::atomic::AtomicBool,
    }

    #[async_trait]
    impl MetadataProvider for FakeMeta {
        async fn metadata(&self, url: &Url) -> Result<ComickMeta, SourceError> {
            if self.offline.load(Ordering::SeqCst) {
                return Err(SourceError::Network("offline".into()));
            }
            Ok(ComickMeta {
                url: Some(url.clone()),
                rating: Some(9.0),
                rating_count: Some(10),
                ..Default::default()
            })
        }
        async fn find_by_title(&self, titles: &[String]) -> Result<Option<Url>, SourceError> {
            self.searches.fetch_add(1, Ordering::SeqCst);
            if self.offline.load(Ordering::SeqCst) {
                return Err(SourceError::Network("offline".into()));
            }
            Ok((titles[0] == "Achável").then(|| Url::parse("https://comick.dev/comic/achavel").unwrap()))
        }
    }

    /// Repositório mínimo: um mangá fixo (id 1) + vínculo em memória.
    struct Repo {
        title: String,
        link: Mutex<Option<ComickLink>>,
    }

    #[async_trait]
    impl LibraryRepository for Repo {
        async fn upsert_series(&self, _: &SeriesInfo) -> Result<MangaId, RepoError> {
            unimplemented!()
        }
        async fn list(&self) -> Result<Vec<LibraryEntry>, RepoError> {
            unimplemented!()
        }
        async fn get(&self, id: MangaId) -> Result<Option<(LibraryEntry, Vec<ChapterInfo>)>, RepoError> {
            let now = Utc::now();
            Ok((id == MangaId(1)).then(|| {
                (
                    LibraryEntry {
                        id,
                        source: SourceId::DemonicScans,
                        url: Url::parse("https://demonicscans.org/manga/x").unwrap(),
                        title: self.title.clone(),
                        alt_titles: vec![],
                        cover_url: None,
                        status: None,
                        kind: None,
                        list: ReadingList::default(),
                        last_read: None,
                        current_chapter: None,
                        last_opened_at: None,
                        last_viewed_at: None,
                        last_read_at: None,
                        unread_count: 0,
                        next_unread: None,
                        latest_release: None,
                        comick_rating: None,
                        comick_votes: None,
                        latest_chapter: None,
                        chapter_count: 0,
                        added_at: now,
                        updated_at: now,
                        checked_at: None,
                    },
                    vec![],
                )
            }))
        }
        async fn find_by_url(&self, _: &Url) -> Result<Option<MangaId>, RepoError> {
            unimplemented!()
        }
        async fn remove(&self, _: MangaId) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn set_list(&self, _: MangaId, _: ReadingList) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn comick_link(&self, _: MangaId) -> Result<Option<ComickLink>, RepoError> {
            Ok(self.link.lock().unwrap().clone())
        }
        async fn save_comick_link(&self, _: MangaId, link: &ComickLink) -> Result<(), RepoError> {
            *self.link.lock().unwrap() = Some(link.clone());
            Ok(())
        }
        async fn mark_viewed(&self, _: MangaId) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn set_current_chapter(&self, _: MangaId, _: domain::ChapterNumber) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn mark_read(&self, _: MangaId, _: domain::ChapterNumber) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn unmark_read(&self, _: MangaId, _: domain::ChapterNumber) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn read_chapters(&self, _: MangaId) -> Result<Vec<domain::ChapterNumber>, RepoError> {
            unimplemented!()
        }
        async fn switch_source(&self, _: MangaId, _: &SeriesInfo) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn settings(&self) -> Result<Option<domain::AppSettings>, RepoError> {
            Ok(None)
        }
        async fn save_settings(&self, _: &domain::AppSettings) -> Result<(), RepoError> {
            unimplemented!()
        }
        async fn reader_prefs(&self, _: MangaId) -> Result<Option<domain::ReaderPrefs>, RepoError> {
            unimplemented!()
        }
        async fn save_reader_prefs(&self, _: MangaId, _: Option<&domain::ReaderPrefs>) -> Result<(), RepoError> {
            unimplemented!()
        }
    }

    struct NoSources;
    impl SourceResolver for NoSources {
        fn for_url(&self, url: &Url) -> Result<Arc<dyn ChapterSource>, SourceError> {
            Err(SourceError::UnsupportedUrl(url.to_string()))
        }
        fn get(&self, _: SourceId) -> Arc<dyn ChapterSource> {
            unimplemented!()
        }
    }

    fn svc(title: &str) -> (LibraryService, Arc<FakeMeta>, Arc<Repo>) {
        let meta = Arc::new(FakeMeta::default());
        let repo = Arc::new(Repo {
            title: title.into(),
            link: Mutex::new(None),
        });
        (
            LibraryService::new(Arc::new(NoSources), repo.clone(), meta.clone()),
            meta,
            repo,
        )
    }

    #[tokio::test]
    async fn matches_once_then_uses_cache() {
        let (s, meta, _) = svc("Achável");
        let m = s.comick(MangaId(1), false).await.unwrap().unwrap();
        assert_eq!(m.rating, Some(9.0));
        s.comick(MangaId(1), false).await.unwrap();
        assert_eq!(meta.searches.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn remembers_not_found() {
        let (s, meta, _) = svc("Inexistente");
        assert!(s.comick(MangaId(1), false).await.unwrap().is_none());
        assert!(s.comick(MangaId(1), false).await.unwrap().is_none());
        assert_eq!(meta.searches.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn manual_link_wins_and_offline_uses_stale_data() {
        let (s, meta, repo) = svc("Inexistente");
        let m = s.link_comick(MangaId(1), "comick.dev/comic/certo").await.unwrap();
        assert_eq!(m.url.unwrap().as_str(), "https://comick.dev/comic/certo");
        assert!(repo.link.lock().unwrap().as_ref().unwrap().manual);

        // Força atualização sem rede: devolve o guardado em vez de erro, sem buscar por título.
        meta.offline.store(true, Ordering::SeqCst);
        let m = s.comick(MangaId(1), true).await.unwrap().unwrap();
        assert_eq!(m.url.unwrap().path(), "/comic/certo");
        assert_eq!(meta.searches.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn rejects_non_comick_urls() {
        let (s, _, _) = svc("X");
        for bad in [
            "https://demonicscans.org/manga/x",
            "https://comick.dev/search?q=x",
            "lixo",
        ] {
            assert_eq!(
                s.link_comick(MangaId(1), bad).await.unwrap_err().code(),
                "invalid_url",
                "{bad}"
            );
        }
    }
}
