//! Domínio do leitor de mangás.
//!
//! Esta crate não depende de rede, banco ou interface: só descreve *o que* existe
//! (mangás, capítulos, metadados) e *quais portas* o resto do sistema precisa
//! implementar. Os scrapers vivem em `infra-sources` e implementam [`ports::ChapterSource`].

pub mod chapter;
pub mod error;
pub mod library;
pub mod manga;
pub mod ports;
pub mod settings;

pub use chapter::{ChapterInfo, ChapterNumber, ChapterPages, ReleaseDate};
pub use error::{RepoError, SourceError};
pub use library::{ComickLink, LibraryEntry, MangaId, ReaderMode, ReaderPrefs, ReadingList};
pub use manga::{ComickMeta, SeriesInfo, SeriesStatus, SourceId};
pub use ports::{ChapterSource, ImageStore, LibraryRepository, MetadataProvider, SourceResolver, StoredImage};
pub use settings::AppSettings;
