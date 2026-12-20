//! Cache de imagens em disco com limite de tamanho (LRU) e limpeza por capítulo.
//!
//! - Cada imagem é um arquivo `<sha256 da URL>` dentro da pasta do cache.
//! - O "último acesso" é o `mtime` do arquivo: sobrevive a reinícios do app.
//! - Ao passar do limite, os arquivos acessados há mais tempo são apagados
//!   (menos os "protegidos": as páginas do capítulo que está sendo lido).
//! - Capítulos baixados por [`ImageCache::prefetch_chapter`] ficam anotados em `chapters.json`
//!   (mangá, capítulo, páginas, último uso). É o que permite apagar "o que ficou para trás" e
//!   "mangás parados há N horas". Apagar a pasta inteira continua seguro.
//! - Nada vai para o banco: apagar a pasta só faz as imagens serem baixadas de novo.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use domain::{ChapterNumber, ImageStore, MangaId, SourceError, StoredImage};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

/// Anotações dos capítulos baixados (fica dentro da pasta do cache).
const REGISTRY_FILE: &str = "chapters.json";

/// Quem baixa a imagem da internet (o app usa `infra_sources::images::download`).
#[async_trait]
pub trait Downloader: Send + Sync {
    async fn download(&self, url: &Url) -> Result<Vec<u8>, SourceError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    pub bytes: u64,
    pub files: usize,
    pub limit: u64,
}

/// Resultado de [`ImageCache::prefetch_chapter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefetchReport {
    /// Páginas do capítulo.
    pub total: usize,
    /// Páginas que ficaram no cache (já estavam ou foram baixadas agora).
    pub cached: usize,
    /// Páginas que falharam no download (o leitor tenta de novo pelo botão da página).
    pub failed: usize,
    /// Faltou espaço: o capítulo inteiro não cabe sem apagar páginas protegidas.
    pub no_room: bool,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    size: u64,
    last_access: SystemTime,
}

#[derive(Default)]
struct Index {
    entries: HashMap<String, Entry>,
    total: u64,
}

impl Index {
    fn insert(&mut self, key: String, entry: Entry) {
        if let Some(old) = self.entries.insert(key, entry) {
            self.total -= old.size;
        }
        self.total += entry.size;
    }

    fn remove(&mut self, key: &str) -> Option<Entry> {
        let e = self.entries.remove(key)?;
        self.total -= e.size;
        Some(e)
    }

    /// Chaves a apagar (mais antigas primeiro) até caber em `limit`, sem tocar em `keep` nem nos `pins`.
    fn victims(&self, limit: u64, keep: &str, pins: &HashSet<String>) -> Vec<String> {
        if self.total <= limit {
            return Vec::new();
        }
        let mut by_age: Vec<(&String, &Entry)> = self
            .entries
            .iter()
            .filter(|(k, _)| k.as_str() != keep && !pins.contains(k.as_str()))
            .collect();
        by_age.sort_by_key(|(_, e)| e.last_access);
        let mut excess = self.total - limit;
        let mut out = Vec::new();
        for (k, e) in by_age {
            if excess == 0 {
                break;
            }
            excess = excess.saturating_sub(e.size);
            out.push(k.clone());
        }
        out
    }

    /// Bytes que podem ser apagados (tudo, menos `keep` e os `pins`).
    fn evictable(&self, keep: &str, pins: &HashSet<String>) -> u64 {
        self.entries
            .iter()
            .filter(|(k, _)| k.as_str() != keep && !pins.contains(k.as_str()))
            .map(|(_, e)| e.size)
            .sum()
    }
}

/// (id do mangá, capítulo).
type ChapterKey = (i64, ChapterNumber);

/// Capítulo anotado: páginas (chaves do cache) e quando foi usado por último (segundos Unix).
#[derive(Debug, Clone)]
struct ChapterEntry {
    keys: Vec<String>,
    last_used: u64,
}

/// Formato de `chapters.json`.
#[derive(Serialize, Deserialize)]
struct StoredChapter {
    manga: i64,
    chapter: ChapterNumber,
    keys: Vec<String>,
    last_used: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Cached,
    NoRoom,
    Failed,
}

pub struct ImageCache<D> {
    dir: PathBuf,
    limit: std::sync::atomic::AtomicU64,
    downloader: D,
    index: Mutex<Index>,
    /// Capítulos baixados por inteiro (alvo da limpeza por capítulo e por tempo parado).
    registry: Mutex<BTreeMap<ChapterKey, ChapterEntry>>,
    /// Páginas que o limite não pode apagar: o capítulo em leitura e a margem.
    pins: Mutex<HashSet<String>>,
    /// Um download por vez para cada imagem (o leitor e o prefetch pedem as mesmas páginas).
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// Marca o arquivo como usado agora (o `mtime` é o "último acesso" do LRU entre reinícios).
fn touch(path: &Path, now: SystemTime) {
    let res = std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_times(std::fs::FileTimes::new().set_modified(now)));
    if let Err(e) = res {
        tracing::debug!(path = %path.display(), error = %e, "cache: não consegui atualizar o mtime");
    }
}

pub fn key_for(url: &Url) -> String {
    hex::encode(Sha256::digest(url.as_str().as_bytes()))
}

fn mime_of(bytes: &[u8]) -> Option<&'static str> {
    infer::get(bytes)
        .map(|t| t.mime_type())
        .filter(|m| m.starts_with("image/"))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn load_registry(dir: &Path) -> BTreeMap<ChapterKey, ChapterEntry> {
    let Ok(bytes) = std::fs::read(dir.join(REGISTRY_FILE)) else {
        return BTreeMap::new();
    };
    match serde_json::from_slice::<Vec<StoredChapter>>(&bytes) {
        Ok(list) => list
            .into_iter()
            .map(|s| {
                (
                    (s.manga, s.chapter),
                    ChapterEntry {
                        keys: s.keys,
                        last_used: s.last_used,
                    },
                )
            })
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "cache: {REGISTRY_FILE} ilegível, recomeçando as anotações");
            BTreeMap::new()
        }
    }
}

impl<D: Downloader> ImageCache<D> {
    /// Abre o cache na pasta (criando se preciso), indexa o que já existe e aplica o limite.
    pub fn open(dir: impl Into<PathBuf>, limit_bytes: u64, downloader: D) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        let mut index = Index::default();
        for item in std::fs::read_dir(&dir)? {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            let meta = item.metadata()?;
            if !meta.is_file() || name == REGISTRY_FILE {
                continue;
            }
            if name.ends_with(".tmp") {
                let _ = std::fs::remove_file(item.path()); // download interrompido
                continue;
            }
            let last_access = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            index.insert(
                name,
                Entry {
                    size: meta.len(),
                    last_access,
                },
            );
        }
        let registry = load_registry(&dir);
        let cache = Self {
            dir,
            limit: limit_bytes.into(),
            downloader,
            index: Mutex::new(index),
            registry: Mutex::new(registry),
            pins: Mutex::new(HashSet::new()),
            locks: Mutex::new(HashMap::new()),
        };
        cache.evict("");
        Ok(cache)
    }

    pub fn limit(&self) -> u64 {
        self.limit.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Muda o limite (Configurações); se diminuiu, apaga os mais antigos na hora.
    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, std::sync::atomic::Ordering::Relaxed);
        self.evict("");
    }

    pub fn stats(&self) -> CacheStats {
        let idx = self.index.lock().expect("lock do cache");
        CacheStats {
            bytes: idx.total,
            files: idx.entries.len(),
            limit: self.limit(),
        }
    }

    /// Apaga tudo (botão "limpar cache" nas configurações).
    pub fn clear(&self) -> std::io::Result<()> {
        let keys: Vec<String> = {
            let mut idx = self.index.lock().expect("lock do cache");
            let keys = idx.entries.keys().cloned().collect();
            *idx = Index::default();
            keys
        };
        for k in keys {
            let _ = std::fs::remove_file(self.path(&k));
        }
        self.registry.lock().expect("lock das anotações").clear();
        self.pins.lock().expect("lock dos pins").clear();
        self.save_registry();
        Ok(())
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(key)
    }

    fn evict(&self, keep: &str) {
        let victims = {
            let pins = self.pins.lock().expect("lock dos pins");
            let mut idx = self.index.lock().expect("lock do cache");
            let v = idx.victims(self.limit(), keep, &pins);
            for k in &v {
                idx.remove(k);
            }
            v
        };
        for k in victims {
            if let Err(e) = std::fs::remove_file(self.path(&k)) {
                tracing::debug!(key = %k, error = %e, "cache: não consegui apagar");
            }
        }
    }

    /// Cabem `len` bytes (no lugar de `key`) sem apagar nada protegido?
    fn has_room(&self, key: &str, len: u64) -> bool {
        let pins = self.pins.lock().expect("lock dos pins");
        let idx = self.index.lock().expect("lock do cache");
        let old = idx.entries.get(key).map_or(0, |e| e.size);
        let after = idx.total - old + len;
        let limit = self.limit();
        after <= limit || after - limit <= idx.evictable(key, &pins)
    }

    /// Marca a imagem como usada agora, se estiver no cache (sem ler o arquivo).
    fn touch_entry(&self, key: &str) -> bool {
        let now = SystemTime::now();
        let known = {
            let mut idx = self.index.lock().expect("lock do cache");
            match idx.entries.get_mut(key) {
                Some(e) => {
                    e.last_access = now;
                    true
                }
                None => false,
            }
        };
        if known {
            touch(&self.path(key), now);
        }
        known
    }

    async fn read_cached(&self, key: &str) -> Option<StoredImage> {
        if !self.index.lock().expect("lock do cache").entries.contains_key(key) {
            return None;
        }
        let path = self.path(key);
        match tokio::fs::read(&path).await {
            Ok(bytes) => {
                let now = SystemTime::now();
                touch(&path, now);
                if let Some(e) = self.index.lock().expect("lock do cache").entries.get_mut(key) {
                    e.last_access = now;
                }
                let mime = mime_of(&bytes).unwrap_or("application/octet-stream");
                Some(StoredImage { bytes, mime })
            }
            Err(_) => {
                self.index.lock().expect("lock do cache").remove(key);
                None
            }
        }
    }

    /// Grava a imagem. `false` = não gravou (sem espaço sem apagar páginas protegidas, ou erro de disco).
    async fn store(&self, key: &str, bytes: &[u8]) -> bool {
        if !self.has_room(key, bytes.len() as u64) {
            tracing::debug!(%key, "cache: sem espaço para guardar a imagem");
            return false;
        }
        let path = self.path(key);
        let tmp = path.with_extension("tmp");
        let written = async {
            tokio::fs::write(&tmp, bytes).await?;
            tokio::fs::rename(&tmp, &path).await
        }
        .await;
        match written {
            Ok(()) => {
                let entry = Entry {
                    size: bytes.len() as u64,
                    last_access: SystemTime::now(),
                };
                self.index.lock().expect("lock do cache").insert(key.to_owned(), entry);
                self.evict(key);
                true
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                tracing::warn!(error = %e, "cache: não consegui gravar a imagem");
                false
            }
        }
    }

    /// Espera a vez desta imagem (quem chegar depois encontra o arquivo pronto).
    async fn lock_for(&self, key: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut map = self.locks.lock().expect("lock dos downloads");
            map.entry(key.to_owned()).or_default().clone()
        };
        lock.lock_owned().await
    }

    fn release_lock(&self, key: &str) {
        let mut map = self.locks.lock().expect("lock dos downloads");
        if map.get(key).is_some_and(|l| Arc::strong_count(l) == 1) {
            map.remove(key);
        }
    }

    async fn download_and_store(&self, key: &str, url: &Url) -> Result<StoredImage, SourceError> {
        // Outro pedido pode ter baixado enquanto esperávamos a vez.
        if let Some(hit) = self.read_cached(key).await {
            return Ok(hit);
        }
        let bytes = self.downloader.download(url).await?;
        let mime = mime_of(&bytes).ok_or_else(|| SourceError::Parse(format!("o arquivo não é uma imagem: {url}")))?;
        self.store(key, &bytes).await;
        Ok(StoredImage { bytes, mime })
    }

    /// Garante a imagem no disco (sem devolver os bytes).
    async fn ensure(&self, url: &Url) -> Outcome {
        let key = key_for(url);
        if self.touch_entry(&key) {
            return Outcome::Cached;
        }
        let guard = self.lock_for(&key).await;
        let outcome = self.ensure_locked(&key, url).await;
        drop(guard);
        self.release_lock(&key);
        outcome
    }

    async fn ensure_locked(&self, key: &str, url: &Url) -> Outcome {
        if self.touch_entry(key) {
            return Outcome::Cached;
        }
        let bytes = match self.downloader.download(url).await {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(%url, error = %e, "cache: página não baixou");
                return Outcome::Failed;
            }
        };
        if mime_of(&bytes).is_none() {
            return Outcome::Failed;
        }
        if self.store(key, &bytes).await {
            Outcome::Cached
        } else {
            Outcome::NoRoom
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /* ---------------- capítulos ---------------- */

    /// Baixa **todas** as páginas do capítulo para o disco (`concurrency` por vez, da primeira
    /// para a última) e anota o capítulo como usado agora.
    ///
    /// `keep_from`: capítulo mais antigo ainda em uso deste mangá (veja
    /// `application::cache_policy::keep_from`). As páginas dele em diante ficam protegidas contra o
    /// LRU; se o capítulo não couber sem apagá-las, o download para e `no_room` vem `true`.
    /// As páginas que sobraram continuam saindo pelo `get` (sem ficar no cache).
    pub async fn prefetch_chapter(
        &self,
        manga: MangaId,
        chapter: ChapterNumber,
        keep_from: Option<ChapterNumber>,
        urls: &[Url],
        concurrency: usize,
    ) -> PrefetchReport {
        self.registry.lock().expect("lock das anotações").insert(
            (manga.0, chapter),
            ChapterEntry {
                keys: urls.iter().map(key_for).collect(),
                last_used: now_secs(),
            },
        );
        self.save_registry();
        self.protect_from(manga, keep_from);

        let full = AtomicBool::new(false);
        // URLs por valor (clonadas): um closure que recebe `&Url` e devolve um bloco async
        // esbarra no erro "FnOnce is not general enough" dentro de comandos do Tauri.
        let outcomes: Vec<Outcome> = stream::iter(urls.to_vec())
            .map(|url: Url| {
                let full = &full;
                async move {
                    if full.load(Ordering::Relaxed) {
                        return Outcome::NoRoom; // já estourou: não gasta rede com o resto
                    }
                    let outcome = self.ensure(&url).await;
                    if outcome == Outcome::NoRoom {
                        full.store(true, Ordering::Relaxed);
                    }
                    outcome
                }
            })
            .buffer_unordered(concurrency.max(1))
            .collect()
            .await;

        PrefetchReport {
            total: urls.len(),
            cached: outcomes.iter().filter(|o| **o == Outcome::Cached).count(),
            failed: outcomes.iter().filter(|o| **o == Outcome::Failed).count(),
            no_room: outcomes.contains(&Outcome::NoRoom),
        }
    }

    /// Protege as páginas dos capítulos anotados deste mangá de `from` em diante (`None` = todos).
    fn protect_from(&self, manga: MangaId, from: Option<ChapterNumber>) {
        let keys: HashSet<String> = {
            let reg = self.registry.lock().expect("lock das anotações");
            reg.iter()
                .filter(|((m, c), _)| *m == manga.0 && from.is_none_or(|f| *c >= f))
                .flat_map(|(_, e)| e.keys.iter().cloned())
                .collect()
        };
        *self.pins.lock().expect("lock dos pins") = keys;
    }

    /// Apaga as páginas dos capítulos anotados deste mangá **anteriores** a `boundary`.
    /// Devolve quantos capítulos saíram.
    pub fn evict_chapters_before(&self, manga: MangaId, boundary: ChapterNumber) -> usize {
        let victims: Vec<ChapterKey> = self
            .registry
            .lock()
            .expect("lock das anotações")
            .keys()
            .filter(|(m, c)| *m == manga.0 && *c < boundary)
            .copied()
            .collect();
        self.drop_chapters(&victims)
    }

    /// Apaga as páginas de todos os capítulos anotados deste mangá (ex.: mangá removido).
    pub fn purge_manga(&self, manga: MangaId) -> usize {
        let victims: Vec<ChapterKey> = self
            .registry
            .lock()
            .expect("lock das anotações")
            .keys()
            .filter(|(m, _)| *m == manga.0)
            .copied()
            .collect();
        self.drop_chapters(&victims)
    }

    /// Apaga as páginas dos mangás que não foram lidos há mais de `ttl`.
    /// Capítulos protegidos (em leitura agora) ficam. Devolve quantos capítulos saíram.
    pub fn purge_idle(&self, ttl: Duration) -> usize {
        self.purge_idle_at(now_secs(), ttl)
    }

    fn purge_idle_at(&self, now: u64, ttl: Duration) -> usize {
        let victims: Vec<ChapterKey> = {
            let pins = self.pins.lock().expect("lock dos pins");
            let reg = self.registry.lock().expect("lock das anotações");
            // Último uso de cada mangá = o do capítulo usado mais recentemente.
            let mut last: HashMap<i64, u64> = HashMap::new();
            for ((m, _), e) in reg.iter() {
                let t = last.entry(*m).or_default();
                *t = (*t).max(e.last_used);
            }
            reg.iter()
                .filter(|((m, _), e)| last[m] + ttl.as_secs() < now && !e.keys.iter().any(|k| pins.contains(k)))
                .map(|(k, _)| *k)
                .collect()
        };
        self.drop_chapters(&victims)
    }

    fn drop_chapters(&self, victims: &[ChapterKey]) -> usize {
        if victims.is_empty() {
            return 0;
        }
        let keys: Vec<String> = {
            let mut reg = self.registry.lock().expect("lock das anotações");
            victims.iter().filter_map(|k| reg.remove(k)).flat_map(|e| e.keys).collect()
        };
        {
            let mut idx = self.index.lock().expect("lock do cache");
            for k in &keys {
                idx.remove(k);
            }
        }
        for k in &keys {
            let _ = std::fs::remove_file(self.path(k));
        }
        self.save_registry();
        victims.len()
    }

    fn save_registry(&self) {
        let stored: Vec<StoredChapter> = {
            let reg = self.registry.lock().expect("lock das anotações");
            reg.iter()
                .map(|((m, c), e)| StoredChapter {
                    manga: *m,
                    chapter: *c,
                    keys: e.keys.clone(),
                    last_used: e.last_used,
                })
                .collect()
        };
        let path = self.dir.join(REGISTRY_FILE);
        let tmp = path.with_extension("tmp");
        let res = serde_json::to_vec(&stored)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&tmp, bytes))
            .and_then(|()| std::fs::rename(&tmp, &path));
        if let Err(e) = res {
            tracing::warn!(error = %e, "cache: não consegui salvar {REGISTRY_FILE}");
        }
    }
}

#[async_trait]
impl<D: Downloader> ImageStore for ImageCache<D> {
    async fn get(&self, url: &Url) -> Result<StoredImage, SourceError> {
        let key = key_for(url);
        if let Some(hit) = self.read_cached(&key).await {
            return Ok(hit);
        }
        let guard = self.lock_for(&key).await;
        let result = self.download_and_store(&key, url).await;
        drop(guard);
        self.release_lock(&key);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// PNG 1x1 válido + preenchimento para controlar o tamanho.
    fn png(size: usize) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        v.resize(size, 0);
        v
    }

    struct Fake {
        calls: AtomicUsize,
        size: usize,
    }

    #[async_trait]
    impl Downloader for Fake {
        async fn download(&self, url: &Url) -> Result<Vec<u8>, SourceError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if url.path().ends_with(".html") {
                return Ok(b"<html>not an image</html>".to_vec());
            }
            Ok(png(self.size))
        }
    }

    fn u(n: usize) -> Url {
        Url::parse(&format!("https://img.example/{n}.png")).unwrap()
    }

    #[tokio::test]
    async fn hit_does_not_download_again() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(
            dir.path(),
            10_000,
            Fake {
                calls: AtomicUsize::new(0),
                size: 100,
            },
        )
        .unwrap();
        let a = cache.get(&u(1)).await.unwrap();
        let b = cache.get(&u(1)).await.unwrap();
        assert_eq!(a.mime, "image/png");
        assert_eq!(a.bytes, b.bytes);
        assert_eq!(cache.downloader.calls.load(Ordering::SeqCst), 1);
        assert_eq!(cache.stats().files, 1);
    }

    #[tokio::test]
    async fn evicts_least_recently_used() {
        let dir = tempfile::tempdir().unwrap();
        // Limite para 3 imagens de 100 bytes.
        let cache = ImageCache::open(
            dir.path(),
            300,
            Fake {
                calls: AtomicUsize::new(0),
                size: 100,
            },
        )
        .unwrap();
        for n in 1..=3 {
            cache.get(&u(n)).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
        cache.get(&u(1)).await.unwrap(); // 1 passa a ser o mais recente
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        cache.get(&u(4)).await.unwrap(); // estoura: sai o 2 (mais antigo)

        let s = cache.stats();
        assert_eq!(s.files, 3);
        assert!(s.bytes <= 300);
        assert!(!dir.path().join(key_for(&u(2))).exists(), "o menos usado foi apagado");
        assert!(dir.path().join(key_for(&u(1))).exists());
    }

    #[tokio::test]
    async fn survives_restart_and_rejects_non_images() {
        let dir = tempfile::tempdir().unwrap();
        {
            let cache = ImageCache::open(
                dir.path(),
                10_000,
                Fake {
                    calls: AtomicUsize::new(0),
                    size: 50,
                },
            )
            .unwrap();
            cache.get(&u(1)).await.unwrap();
            assert!(
                cache
                    .get(&Url::parse("https://img.example/x.html").unwrap())
                    .await
                    .is_err()
            );
        }
        let cache = ImageCache::open(
            dir.path(),
            10_000,
            Fake {
                calls: AtomicUsize::new(0),
                size: 50,
            },
        )
        .unwrap();
        assert_eq!(cache.stats().files, 1, "a página HTML não foi guardada");
        cache.get(&u(1)).await.unwrap();
        assert_eq!(
            cache.downloader.calls.load(Ordering::SeqCst),
            0,
            "veio do disco após reiniciar"
        );
    }

    #[tokio::test]
    async fn set_limit_evicts_immediately() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(
            dir.path(),
            10_000,
            Fake {
                calls: AtomicUsize::new(0),
                size: 100,
            },
        )
        .unwrap();
        for n in 1..=5 {
            cache.get(&u(n)).await.unwrap();
        }
        cache.set_limit(250);
        assert!(cache.stats().bytes <= 250);
        assert_eq!(cache.stats().limit, 250);
    }

    #[tokio::test]
    async fn shrinks_on_open_when_limit_is_lower() {
        let dir = tempfile::tempdir().unwrap();
        {
            let cache = ImageCache::open(
                dir.path(),
                10_000,
                Fake {
                    calls: AtomicUsize::new(0),
                    size: 100,
                },
            )
            .unwrap();
            for n in 1..=5 {
                cache.get(&u(n)).await.unwrap();
            }
        }
        let cache = ImageCache::open(
            dir.path(),
            250,
            Fake {
                calls: AtomicUsize::new(0),
                size: 100,
            },
        )
        .unwrap();
        assert!(cache.stats().bytes <= 250);
    }

    fn ch(v: f64) -> ChapterNumber {
        ChapterNumber::new(v).unwrap()
    }

    fn cache_of(dir: &Path, limit: u64) -> ImageCache<Fake> {
        ImageCache::open(
            dir,
            limit,
            Fake {
                calls: AtomicUsize::new(0),
                size: 100,
            },
        )
        .unwrap()
    }

    #[tokio::test]
    async fn prefetch_downloads_the_whole_chapter_once() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache_of(dir.path(), 10_000);
        let urls: Vec<Url> = (1..=6).map(u).collect();
        let r = cache.prefetch_chapter(MangaId(1), ch(1.0), None, &urls, 3).await;
        assert_eq!((r.total, r.cached, r.failed, r.no_room), (6, 6, 0, false));
        assert_eq!(cache.stats().files, 6);
        // De novo: tudo veio do disco.
        let calls = cache.downloader.calls.load(Ordering::SeqCst);
        cache.prefetch_chapter(MangaId(1), ch(1.0), None, &urls, 3).await;
        assert_eq!(cache.downloader.calls.load(Ordering::SeqCst), calls);
    }

    #[tokio::test]
    async fn prefetch_reports_no_room_instead_of_evicting_the_chapter_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache_of(dir.path(), 250); // cabem 2 páginas de 100 bytes
        let urls: Vec<Url> = (1..=5).map(u).collect();
        let r = cache.prefetch_chapter(MangaId(1), ch(1.0), None, &urls, 1).await;
        assert!(r.no_room);
        assert_eq!(r.cached, 2);
        assert!(cache.stats().bytes <= 250, "o limite nunca é ultrapassado");
    }

    #[tokio::test]
    async fn chapters_before_the_boundary_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache_of(dir.path(), 10_000);
        for c in 1..=4 {
            let urls = vec![u(c * 10)];
            cache.prefetch_chapter(MangaId(1), ch(f64::from(c as u32)), None, &urls, 1).await;
        }
        // Lendo o 5 com margem 1: boundary = 4 → saem 1, 2 e 3.
        assert_eq!(cache.evict_chapters_before(MangaId(1), ch(4.0)), 3);
        assert_eq!(cache.stats().files, 1);
        assert!(dir.path().join(key_for(&u(40))).exists());
        assert!(!dir.path().join(key_for(&u(10))).exists());
        // Outro mangá não é afetado.
        cache.prefetch_chapter(MangaId(2), ch(1.0), None, &[u(99)], 1).await;
        assert_eq!(cache.evict_chapters_before(MangaId(1), ch(100.0)), 1);
        assert!(dir.path().join(key_for(&u(99))).exists());
    }

    #[tokio::test]
    async fn idle_manga_is_purged_but_the_one_in_use_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache_of(dir.path(), 10_000);
        cache.prefetch_chapter(MangaId(1), ch(1.0), None, &[u(1)], 1).await;
        cache.prefetch_chapter(MangaId(2), ch(1.0), None, &[u(2)], 1).await; // protege o mangá 2
        let ttl = Duration::from_secs(24 * 3600);
        assert_eq!(cache.purge_idle_at(now_secs() + 23 * 3600, ttl), 0, "ainda dentro de 24 h");
        assert_eq!(cache.purge_idle_at(now_secs() + 25 * 3600, ttl), 1, "só o mangá 1 saiu");
        assert!(!dir.path().join(key_for(&u(1))).exists());
        assert!(dir.path().join(key_for(&u(2))).exists());
    }

    #[tokio::test]
    async fn chapter_notes_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        {
            let cache = cache_of(dir.path(), 10_000);
            cache.prefetch_chapter(MangaId(1), ch(1.0), None, &[u(1)], 1).await;
        }
        let cache = cache_of(dir.path(), 10_000);
        assert_eq!(cache.stats().files, 1, "chapters.json não conta como imagem");
        assert_eq!(cache.purge_manga(MangaId(1)), 1);
        assert_eq!(cache.stats().files, 0);
    }
}
