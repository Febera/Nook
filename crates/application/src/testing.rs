//! Implementações falsas das portas, para testar os casos de uso sem rede e sem banco.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use domain::{
    ChapterInfo, ChapterNumber, ChapterPages, ChapterSource, ComickLink, ComickMeta, LibraryEntry, LibraryRepository,
    MangaId, MetadataProvider, ReaderPrefs, ReadingList, RepoError, SeriesInfo, SourceError, SourceId, SourceResolver,
};
use url::Url;

use crate::LibraryService;

/// Fonte falsa. `id` decide se finge ser webtoons ou vortex; `fail` simula a fonte fora do ar.
pub struct FakeSource {
    pub id: SourceId,
    pub chapters: Mutex<Vec<f64>>,
    pub locked_last: bool,
    pub fail: std::sync::atomic::AtomicBool,
    /// Para o vortex: título pelo qual ela "acha" a obra.
    pub known_title: Option<String>,
}

impl FakeSource {
    pub fn new(chapters: &[f64]) -> Self {
        Self {
            id: SourceId::Webtoons,
            chapters: Mutex::new(chapters.to_vec()),
            locked_last: false,
            fail: false.into(),
            known_title: None,
        }
    }

    pub fn vortex(title: &str, chapters: &[f64]) -> Self {
        Self {
            id: SourceId::VortexScans,
            known_title: Some(title.into()),
            ..Self::new(chapters)
        }
    }

    pub fn set_chapters(&self, chapters: &[f64]) {
        *self.chapters.lock().unwrap() = chapters.to_vec();
    }

    pub fn set_fail(&self, fail: bool) {
        self.fail.store(fail, std::sync::atomic::Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), SourceError> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            Err(SourceError::Network("fora do ar".into()))
        } else {
            Ok(())
        }
    }

    fn host(&self) -> &'static str {
        if self.id == SourceId::VortexScans {
            "vortexscans.org"
        } else {
            "www.webtoons.com"
        }
    }
}

#[async_trait]
impl ChapterSource for FakeSource {
    fn id(&self) -> SourceId {
        self.id
    }
    fn handles(&self, url: &Url) -> bool {
        url.host_str() == Some(self.host())
    }
    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError> {
        self.check()?;
        let chapters = self.chapters.lock().unwrap().clone();
        let last = chapters.iter().copied().fold(f64::MIN, f64::max);
        Ok(SeriesInfo {
            source: self.id,
            url: url.clone(),
            title: self.known_title.clone().unwrap_or_else(|| "Teste".into()),
            alt_titles: vec![],
            cover_url: None,
            status: None,
            kind: None,
            chapters: chapters
                .iter()
                .map(|&n| ChapterInfo {
                    number: ChapterNumber::new(n).unwrap(),
                    title: None,
                    url: Url::parse(&format!("https://{}/ep?n={n}", self.host())).unwrap(),
                    released: None,
                    locked: self.locked_last && (n - last).abs() < f64::EPSILON,
                })
                .collect(),
        })
    }
    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError> {
        self.check()?;
        Ok(ChapterPages {
            chapter_url: chapter_url.clone(),
            images: vec![Url::parse(&format!("https://cdn.{}/1.jpg", self.host())).unwrap()],
            referer: Url::parse(&format!("https://{}/", self.host())).unwrap(),
        })
    }
    async fn find_by_title(&self, titles: &[String]) -> Result<Option<SeriesInfo>, SourceError> {
        self.check()?;
        match &self.known_title {
            Some(t) if titles.contains(t) => Ok(Some(
                self.series(&Url::parse("https://vortexscans.org/series/x").unwrap())
                    .await?,
            )),
            _ => Ok(None),
        }
    }
}

pub struct Resolver {
    pub main: Arc<FakeSource>,
    pub vortex: Arc<FakeSource>,
}

impl SourceResolver for Resolver {
    fn for_url(&self, url: &Url) -> Result<Arc<dyn ChapterSource>, SourceError> {
        if self.main.handles(url) {
            Ok(self.main.clone())
        } else {
            Err(SourceError::UnsupportedUrl(url.to_string()))
        }
    }
    fn get(&self, id: SourceId) -> Arc<dyn ChapterSource> {
        if id == SourceId::VortexScans {
            self.vortex.clone()
        } else {
            self.main.clone()
        }
    }
}

/// Repositório em memória que imita o SQLite (inclusive `latest_chapter`).
#[derive(Default)]
pub struct MemRepo {
    rows: Mutex<Vec<(LibraryEntry, Vec<ChapterInfo>)>>,
    prefs: Mutex<HashMap<MangaId, ReaderPrefs>>,
    read: Mutex<HashMap<MangaId, Vec<ChapterNumber>>>,
    settings: Mutex<Option<domain::AppSettings>>,
}

impl MemRepo {
    fn with<T>(&self, id: MangaId, f: impl FnOnce(&mut LibraryEntry) -> T) -> Result<T, RepoError> {
        let mut rows = self.rows.lock().unwrap();
        let (e, _) = rows
            .iter_mut()
            .find(|(e, _)| e.id == id)
            .ok_or_else(|| RepoError(format!("mangá {id} não existe")))?;
        Ok(f(e))
    }
}

#[async_trait]
impl LibraryRepository for MemRepo {
    async fn upsert_series(&self, s: &SeriesInfo) -> Result<MangaId, RepoError> {
        let mut rows = self.rows.lock().unwrap();
        let latest = s.chapters.iter().filter(|c| !c.locked).map(|c| c.number).max();
        let count = u32::try_from(s.chapters.len()).unwrap();
        if let Some((e, ch)) = rows.iter_mut().find(|(e, _)| e.url == s.url) {
            e.latest_chapter = latest;
            e.chapter_count = count;
            *ch = s.chapters.clone();
            return Ok(e.id);
        }
        let id = MangaId(i64::try_from(rows.len()).unwrap() + 1);
        let now = Utc::now();
        rows.push((
            LibraryEntry {
                id,
                source: s.source,
                url: s.url.clone(),
                title: s.title.clone(),
                alt_titles: s.alt_titles.clone(),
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
                latest_chapter: latest,
                chapter_count: count,
                added_at: now,
                updated_at: now,
                checked_at: Some(now),
            },
            s.chapters.clone(),
        ));
        Ok(id)
    }
    async fn list(&self) -> Result<Vec<LibraryEntry>, RepoError> {
        Ok(self.rows.lock().unwrap().iter().map(|r| with_unread(r).0).collect())
    }
    async fn get(&self, id: MangaId) -> Result<Option<(LibraryEntry, Vec<ChapterInfo>)>, RepoError> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(e, _)| e.id == id)
            .map(with_unread))
    }
    async fn find_by_url(&self, url: &Url) -> Result<Option<MangaId>, RepoError> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(e, _)| &e.url == url)
            .map(|(e, _)| e.id))
    }
    async fn remove(&self, id: MangaId) -> Result<(), RepoError> {
        self.rows.lock().unwrap().retain(|(e, _)| e.id != id);
        Ok(())
    }
    async fn set_list(&self, id: MangaId, list: ReadingList) -> Result<(), RepoError> {
        self.with(id, |e| e.list = list)
    }
    async fn comick_link(&self, _: MangaId) -> Result<Option<ComickLink>, RepoError> {
        Ok(None)
    }
    async fn save_comick_link(&self, _: MangaId, _: &ComickLink) -> Result<(), RepoError> {
        Ok(())
    }
    async fn mark_viewed(&self, id: MangaId) -> Result<(), RepoError> {
        self.with(id, |e| e.last_viewed_at = Some(Utc::now()))
    }
    async fn set_current_chapter(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        self.with(id, |e| {
            e.current_chapter = Some(chapter);
            e.last_viewed_at = Some(Utc::now());
        })
    }
    async fn mark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        self.with(id, |e| {
            e.last_read = e.last_read.max(Some(chapter));
            e.last_read_at = Some(Utc::now());
        })?;
        let mut read = self.read.lock().unwrap();
        let v = read.entry(id).or_default();
        if !v.contains(&chapter) {
            v.push(chapter);
            v.sort();
        }
        Ok(())
    }
    async fn unmark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        let mut read = self.read.lock().unwrap();
        let v = read.entry(id).or_default();
        v.retain(|c| *c != chapter);
        let max = v.iter().copied().max();
        drop(read);
        self.with(id, |e| e.last_read = max)
    }
    async fn read_chapters(&self, id: MangaId) -> Result<Vec<ChapterNumber>, RepoError> {
        Ok(self.read.lock().unwrap().get(&id).cloned().unwrap_or_default())
    }
    async fn switch_source(&self, id: MangaId, s: &SeriesInfo) -> Result<(), RepoError> {
        let mut rows = self.rows.lock().unwrap();
        let (e, ch) = rows
            .iter_mut()
            .find(|(e, _)| e.id == id)
            .ok_or_else(|| RepoError(format!("mangá {id} não existe")))?;
        e.source = s.source;
        e.url = s.url.clone();
        e.latest_chapter = s.chapters.iter().filter(|c| !c.locked).map(|c| c.number).max();
        e.chapter_count = u32::try_from(s.chapters.len()).unwrap();
        *ch = s.chapters.clone();
        Ok(())
    }
    async fn settings(&self) -> Result<Option<domain::AppSettings>, RepoError> {
        Ok(*self.settings.lock().unwrap())
    }
    async fn save_settings(&self, s: &domain::AppSettings) -> Result<(), RepoError> {
        *self.settings.lock().unwrap() = Some(*s);
        Ok(())
    }
    async fn reader_prefs(&self, id: MangaId) -> Result<Option<ReaderPrefs>, RepoError> {
        Ok(self.prefs.lock().unwrap().get(&id).copied())
    }
    async fn save_reader_prefs(&self, id: MangaId, prefs: Option<&ReaderPrefs>) -> Result<(), RepoError> {
        let mut map = self.prefs.lock().unwrap();
        match prefs {
            Some(p) => map.insert(id, *p),
            None => map.remove(&id),
        };
        Ok(())
    }
}

/// Calcula `unread_count` como o SQL faz.
fn with_unread((e, ch): &(LibraryEntry, Vec<ChapterInfo>)) -> (LibraryEntry, Vec<ChapterInfo>) {
    let mut e = e.clone();
    let unread: Vec<_> = ch
        .iter()
        .filter(|c| !c.locked && Some(c.number) > e.last_read)
        .map(|c| c.number)
        .collect();
    e.unread_count = u32::try_from(unread.len()).unwrap();
    e.next_unread = unread.into_iter().min();
    (e, ch.clone())
}

/// Provedor de metadados que nunca acha nada (para testes que não tratam do comick).
pub struct NoMeta;

#[async_trait]
impl MetadataProvider for NoMeta {
    async fn metadata(&self, url: &Url) -> Result<ComickMeta, SourceError> {
        Err(SourceError::NotFound(url.to_string()))
    }
    async fn find_by_title(&self, _: &[String]) -> Result<Option<Url>, SourceError> {
        Ok(None)
    }
}

/// Serviço com fonte falsa contendo os capítulos dados (todos gratuitos).
pub fn service(chapters: &[f64]) -> LibraryService {
    service_with(FakeSource::new(chapters))
}

pub fn service_with(source: FakeSource) -> LibraryService {
    sources_and_service(source, FakeSource::vortex("—", &[])).2
}

/// Serviço + acesso às fontes falsas (para mudar capítulos ou derrubar a fonte no meio do teste).
pub fn sources_and_service(main: FakeSource, vortex: FakeSource) -> (Arc<FakeSource>, Arc<FakeSource>, LibraryService) {
    let main = Arc::new(main);
    let vortex = Arc::new(vortex);
    let svc = LibraryService::new(
        Arc::new(Resolver {
            main: main.clone(),
            vortex: vortex.clone(),
        }),
        Arc::new(MemRepo::default()),
        Arc::new(NoMeta),
    );
    (main, vortex, svc)
}

pub const URL: &str = "https://www.webtoons.com/en/x/list?title_no=1";
