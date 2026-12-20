//! Persistência local.
//!
//! - [`SqliteRepository`]: biblioteca e progresso (SQLite com migrations embutidas).
//! - [`ImageCache`]: capas e páginas em disco, com limite de tamanho (LRU).

pub mod image_cache;
pub mod sqlite_repo;

pub use image_cache::{CacheStats, Downloader, ImageCache, PrefetchReport};
pub use sqlite_repo::SqliteRepository;
