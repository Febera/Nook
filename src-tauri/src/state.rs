use std::path::Path;
use std::sync::Arc;

use application::LibraryService;
use async_trait::async_trait;
use domain::SourceError;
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
