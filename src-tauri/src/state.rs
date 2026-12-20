use std::path::Path;
use std::sync::Arc;

use std::time::Duration;

use application::{LibraryService, cache_policy};
use async_trait::async_trait;
use domain::{ChapterNumber, MangaId, SourceError};
use infra_sources::{Comick, HttpClient, Sources, images};
use infra_storage::{Downloader, ImageCache, SqliteRepository};
use url::Url;

/// Liga o cache (infra-storage) ao download com Referer (infra-sources).
pub struct HttpDownloader(HttpClient);

#[async_trait]
impl Downloader for HttpDownloader {
    async fn download(&self, url: &Url) -> Result<Vec<u8>, SourceError> {
        Ok(images::download(&self.0, url).await?.bytes)
    }
}

pub type Images = ImageCache<HttpDownloader>;

pub struct AppState {
    pub library: LibraryService,
    pub images: Arc<Images>,
}

impl AppState {
    pub async fn build(data_dir: &Path, cache_dir: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let http = HttpClient::new()?;
        let repo = Arc::new(SqliteRepository::open(&data_dir.join("library.db")).await?);
        let library = LibraryService::new(Arc::new(Sources::new(&http)), repo, Arc::new(Comick::new(http.clone())));
        // O limite do cache vem das Configurações.
        let settings = library.settings().await?;
        let images = ImageCache::open(
            cache_dir.join("images"),
            settings.cache_limit_bytes(),
            HttpDownloader(http.clone()),
        )?;
        let stats = images.stats();
        tracing::info!(
            files = stats.files,
            mb = stats.bytes / (1024 * 1024),
            "cache de imagens aberto"
        );
        Ok(Self {
            library,
            images: Arc::new(images),
        })
    }
}

impl AppState {
    /// Capítulo mais antigo do mangá que ainda deve ficar no cache ao ler `current`
    /// (`None` = nada para soltar). Respeita "ignorar capítulos decimais" do mangá.
    pub async fn cache_boundary(&self, id: MangaId, current: ChapterNumber) -> Option<ChapterNumber> {
        let (_, chapters) = self.library.get(id).await.ok()?;
        let skip_decimals = self.library.reader_prefs(id).await.ok()?.prefs.skip_decimals;
        let numbers: Vec<ChapterNumber> = chapters.iter().filter(|c| !c.locked).map(|c| c.number).collect();
        let order = cache_policy::reading_order(numbers, skip_decimals, current);
        cache_policy::keep_from(&order, current, cache_policy::KEEP_BEHIND)
    }

    /// Ao abrir o capítulo `current`: apaga do cache os que ficaram para trás da margem.
    pub async fn trim_cache_behind(&self, id: MangaId, current: ChapterNumber) {
        if let Some(boundary) = self.cache_boundary(id, current).await {
            let n = self.images.evict_chapters_before(id, boundary);
            if n > 0 {
                tracing::info!(%id, chapters = n, %boundary, "cache: capítulos para trás apagados");
            }
        }
    }

    /// Apaga as páginas dos mangás parados há mais de `ttl_hours` (0 = desligado).
    pub fn purge_idle_cache(&self, ttl_hours: u32) -> usize {
        if ttl_hours == 0 {
            return 0;
        }
        self.images
            .purge_idle(Duration::from_secs(u64::from(ttl_hours) * 3600))
    }
}
