use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::chapter::ChapterInfo;

/// Fontes de capítulos suportadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    DemonicScans,
    Webtoons,
    VortexScans,
    RoliaScan,
}

impl SourceId {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::DemonicScans => "Demonic Scans",
            Self::Webtoons => "Webtoons",
            Self::VortexScans => "Vortex Scans",
            Self::RoliaScan => "Rolia Scans",
        }
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesStatus {
    Ongoing,
    Completed,
    Hiatus,
    Dropped,
}

impl SeriesStatus {
    /// Interpreta textos comuns dos sites ("Ongoing", "COMPLETED", "Em andamento"...).
    pub fn from_text(text: &str) -> Option<Self> {
        let t = text.trim().to_lowercase();
        if t.is_empty() {
            return None;
        }
        let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
        if has(&["complet", "finished", "ended", "conclu"]) {
            Some(Self::Completed)
        } else if has(&["hiatus", "pause", "hiato"]) {
            Some(Self::Hiatus)
        } else if has(&["drop", "cancel"]) {
            Some(Self::Dropped)
        } else if has(&["ongoing", "releasing", "up every", "upevery", "andamento", "publishing"]) {
            Some(Self::Ongoing)
        } else {
            None
        }
    }
}

/// O que um scraper extrai da página de uma obra.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesInfo {
    pub source: SourceId,
    pub url: Url,
    pub title: String,
    pub alt_titles: Vec<String>,
    pub cover_url: Option<Url>,
    pub status: Option<SeriesStatus>,
    /// "Manhwa", "Manga", "Action"... cada site usa um rótulo diferente.
    pub kind: Option<String>,
    /// Ordenados do mais novo para o mais antigo.
    pub chapters: Vec<ChapterInfo>,
}

impl SeriesInfo {
    /// Ordena do mais novo para o mais antigo e remove números repetidos.
    pub fn normalize_chapters(&mut self) {
        self.chapters.sort_by_key(|c| std::cmp::Reverse(c.number));
        self.chapters.dedup_by(|a, b| a.number == b.number);
    }

    pub fn latest_free_chapter(&self) -> Option<&ChapterInfo> {
        self.chapters.iter().find(|c| !c.locked)
    }
}

/// Metadados vindos do comick.dev (só imagens de fundo e avaliação).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ComickMeta {
    pub url: Option<Url>,
    pub title: Option<String>,
    /// Nota como o comick exibe (normalmente 0–10).
    pub rating: Option<f32>,
    pub rating_count: Option<u32>,
    pub cover_url: Option<Url>,
    /// Imagens da seção de fotos/artes, usadas no fundo borrado.
    pub gallery: Vec<Url>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_from_text() {
        assert_eq!(SeriesStatus::from_text("Ongoing"), Some(SeriesStatus::Ongoing));
        assert_eq!(SeriesStatus::from_text("COMPLETED"), Some(SeriesStatus::Completed));
        assert_eq!(
            SeriesStatus::from_text("UP EVERY WEDNESDAY"),
            Some(SeriesStatus::Ongoing)
        );
        assert_eq!(SeriesStatus::from_text("???"), None);
    }
}
