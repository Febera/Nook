//! Cache de imagens em disco com limite de tamanho (LRU).
//!
//! - Cada imagem é um arquivo `<sha256 da URL>` dentro da pasta do cache.
//! - O "último acesso" é o `mtime` do arquivo: sobrevive a reinícios do app.
//! - Ao passar do limite, os arquivos acessados há mais tempo são apagados.
//! - Nada vai para o banco: apagar a pasta só faz as imagens serem baixadas de novo.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use async_trait::async_trait;
use domain::{ImageStore, SourceError, StoredImage};
use sha2::{Digest, Sha256};
use url::Url;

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

    /// Chaves a apagar (mais antigas primeiro) até caber em `limit`, sem tocar em `keep`.
    fn victims(&self, limit: u64, keep: &str) -> Vec<String> {
        if self.total <= limit {
            return Vec::new();
        }
        let mut by_age: Vec<(&String, &Entry)> = self.entries.iter().filter(|(k, _)| k.as_str() != keep).collect();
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
}

pub struct ImageCache<D> {
    dir: PathBuf,
    limit: std::sync::atomic::AtomicU64,
    downloader: D,
    index: Mutex<Index>,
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
            if !meta.is_file() {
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
        let cache = Self {
            dir,
            limit: limit_bytes.into(),
            downloader,
            index: Mutex::new(index),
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
        Ok(())
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(key)
    }

    fn evict(&self, keep: &str) {
        let victims = {
            let mut idx = self.index.lock().expect("lock do cache");
            let v = idx.victims(self.limit(), keep);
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

    async fn store(&self, key: &str, bytes: &[u8]) {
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
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                tracing::warn!(error = %e, "cache: não consegui gravar a imagem");
            }
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[async_trait]
impl<D: Downloader> ImageStore for ImageCache<D> {
    async fn get(&self, url: &Url) -> Result<StoredImage, SourceError> {
        let key = key_for(url);
        if let Some(hit) = self.read_cached(&key).await {
            return Ok(hit);
        }
        let bytes = self.downloader.download(url).await?;
        let mime = mime_of(&bytes).ok_or_else(|| SourceError::Parse(format!("o arquivo não é uma imagem: {url}")))?;
        self.store(&key, &bytes).await;
        Ok(StoredImage { bytes, mime })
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
}
