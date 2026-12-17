use std::sync::Arc;

use domain::{ChapterSource, SourceError, SourceId, SourceResolver};
use url::Url;

use crate::{DemonicScans, HttpClient, RoliaScan, VortexScans, Webtoons};

/// Conjunto das fontes disponíveis. A aplicação escolhe a fonte pela URL ou pelo `SourceId`.
#[derive(Clone)]
pub struct Sources {
    all: Vec<Arc<dyn ChapterSource>>,
}

impl Sources {
    pub fn new(http: &HttpClient) -> Self {
        Self {
            all: vec![
                Arc::new(DemonicScans::new(http.clone())),
                Arc::new(Webtoons::new(http.clone())),
                Arc::new(VortexScans::new(http.clone())),
                Arc::new(RoliaScan::new(http.clone())),
            ],
        }
    }

    pub fn for_url(&self, url: &Url) -> Result<Arc<dyn ChapterSource>, SourceError> {
        self.all
            .iter()
            .find(|s| s.handles(url))
            .cloned()
            .ok_or_else(|| SourceError::UnsupportedUrl(url.to_string()))
    }

    pub fn get(&self, id: SourceId) -> Arc<dyn ChapterSource> {
        self.all
            .iter()
            .find(|s| s.id() == id)
            .cloned()
            .expect("toda SourceId tem um adaptador registrado")
    }
}

impl SourceResolver for Sources {
    fn for_url(&self, url: &Url) -> Result<Arc<dyn ChapterSource>, SourceError> {
        Sources::for_url(self, url)
    }

    fn get(&self, id: SourceId) -> Arc<dyn ChapterSource> {
        Sources::get(self, id)
    }
}
