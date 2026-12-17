//! Adaptadores de scraping.
//!
//! Cada fonte separa duas coisas:
//! - **busca** (`HttpClient`): rede, cabeçalhos, detecção de bloqueio;
//! - **parse** (funções `parse_*` puras sobre `&str`): testáveis offline com HTML salvo.
//!
//! Quando um site muda o layout, só o parse daquela fonte precisa ser ajustado,
//! e os testes em `tests/` mostram exatamente o que quebrou.

pub mod comick;
pub mod dates;
pub mod html;
pub mod http;
pub mod images;
pub mod numbers;
pub mod registry;
pub mod sources;
pub mod title_match;

pub use comick::Comick;
pub use http::{Fetched, HttpClient};
pub use registry::Sources;
pub use sources::{demonic::DemonicScans, rolia::RoliaScan, vortex::VortexScans, webtoons::Webtoons};
