//! Casos de uso. Depende só das portas do domínio: fontes, banco e cache entram por trait,
//! então tudo aqui é testável com implementações falsas.

pub mod cache_policy;
pub mod comick;
pub mod error;
pub mod fallback;
pub mod library;
pub mod reader;
pub mod settings;
pub mod updates;

pub use error::AppError;
pub use library::LibraryService;

#[cfg(test)]
pub(crate) mod testing;
