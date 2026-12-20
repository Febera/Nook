//! Biblioteca do usuário: o que fica salvo no banco (metadados e progresso, nunca imagens).

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{ChapterNumber, SeriesStatus, SourceId};

/// Identificador interno de um mangá na biblioteca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MangaId(pub i64);

impl fmt::Display for MangaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Listas. Um mangá fica em exatamente uma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReadingList {
    /// Manual. Lista padrão de quem acabou de ser adicionado.
    #[default]
    PlanToRead,
    /// Automática: abriu um capítulo que não é o último.
    Reading,
    /// Automática: chegou ao último capítulo disponível.
    Following,
    /// Manual.
    Completed,
    /// Manual.
    Dropped,
}

impl ReadingList {
    pub const ALL: [Self; 5] = [
        Self::PlanToRead,
        Self::Reading,
        Self::Following,
        Self::Completed,
        Self::Dropped,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlanToRead => "plan_to_read",
            Self::Reading => "reading",
            Self::Following => "following",
            Self::Completed => "completed",
            Self::Dropped => "dropped",
        }
    }
}

impl FromStr for ReadingList {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|l| l.as_str() == s)
            .ok_or_else(|| format!("lista desconhecida: {s}"))
    }
}

/// Um mangá da biblioteca, com o resumo necessário para listas e cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: MangaId,
    pub source: SourceId,
    pub url: Url,
    pub title: String,
    pub alt_titles: Vec<String>,
    pub cover_url: Option<Url>,
    pub status: Option<SeriesStatus>,
    pub kind: Option<String>,
    pub list: ReadingList,
    /// Maior capítulo lido (base do progresso: carrossel, continuar, não lidos).
    pub last_read: Option<ChapterNumber>,
    /// Capítulo aberto por último (o "continuar" abre ele do topo se ainda não terminou).
    pub current_chapter: Option<ChapterNumber>,
    /// Quando um capítulo foi aberto pela última vez (ordem do "Continuar lendo").
    pub last_opened_at: Option<DateTime<Utc>>,
    /// Quando o mangá foi clicado por último (página da obra ou capítulo).
    pub last_viewed_at: Option<DateTime<Utc>>,
    /// Quando um capítulo foi marcado como lido pela última vez (ordem do "Todos os títulos").
    pub last_read_at: Option<DateTime<Utc>>,
    /// Maior número de capítulo gratuito conhecido.
    pub latest_chapter: Option<ChapterNumber>,
    pub chapter_count: u32,
    /// Capítulos gratuitos depois do último lido (carrossel "Atualizações recentes").
    pub unread_count: u32,
    /// Primeiro capítulo gratuito depois do último lido.
    pub next_unread: Option<ChapterNumber>,
    /// Data do capítulo gratuito mais recente.
    pub latest_release: Option<crate::ReleaseDate>,
    /// Nota e votos do comick (se vinculado).
    pub comick_rating: Option<f32>,
    pub comick_votes: Option<u32>,
    pub added_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Última vez que a lista de capítulos foi buscada na fonte.
    pub checked_at: Option<DateTime<Utc>>,
}

impl SourceId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DemonicScans => "demonic_scans",
            Self::Webtoons => "webtoons",
            Self::VortexScans => "vortex_scans",
            Self::RoliaScan => "rolia_scan",
        }
    }
}

impl FromStr for SourceId {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        [Self::DemonicScans, Self::Webtoons, Self::VortexScans, Self::RoliaScan]
            .into_iter()
            .find(|x| x.as_str() == s)
            .ok_or_else(|| format!("fonte desconhecida: {s}"))
    }
}

impl SeriesStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ongoing => "ongoing",
            Self::Completed => "completed",
            Self::Hiatus => "hiatus",
            Self::Dropped => "dropped",
        }
    }
}

impl FromStr for SeriesStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        [Self::Ongoing, Self::Completed, Self::Hiatus, Self::Dropped]
            .into_iter()
            .find(|x| x.as_str() == s)
            .ok_or_else(|| format!("status desconhecido: {s}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for l in ReadingList::ALL {
            assert_eq!(l.as_str().parse::<ReadingList>().unwrap(), l);
        }
        for s in [
            SourceId::DemonicScans,
            SourceId::Webtoons,
            SourceId::VortexScans,
            SourceId::RoliaScan,
        ] {
            assert_eq!(s.as_str().parse::<SourceId>().unwrap(), s);
        }
        assert_eq!(ReadingList::default(), ReadingList::PlanToRead);
    }
}

/// Vínculo de um mangá com a obra no comick.dev (fundo borrado, nota e votos).
///
/// `meta.url == None` significa "procurei e não achei": evita repetir a busca a cada abertura.
/// `manual` é verdadeiro quando o usuário corrigiu o vínculo; aí o app nunca troca sozinho.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComickLink {
    pub meta: crate::ComickMeta,
    pub manual: bool,
    pub fetched_at: DateTime<Utc>,
}

/// Modo do leitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderMode {
    /// Um capítulo por vez, rolagem vertical, botões anterior/próximo.
    #[default]
    Chapter,
    /// Capítulos emendados um depois do outro.
    Infinite,
}

/// Ajustes do leitor (botão flutuante). Salvos por mangá; sem registro = padrão global.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReaderPrefs {
    pub mode: ReaderMode,
    /// Largura da coluna de páginas, em % da janela (20–100).
    pub zoom: u8,
    /// Páginas ocupam a largura toda da janela (ignora o zoom).
    pub fit_width: bool,
    /// Mantém a proporção original da imagem. Desligado: cada página ocupa a altura da tela.
    pub keep_aspect: bool,
    /// Ao navegar, ignora capítulos decimais (2.5, 2.1…): do 2 vai direto para o 3.
    /// `serde(default)`: ajustes salvos antes desta opção continuam válidos.
    #[serde(default)]
    pub skip_decimals: bool,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            mode: ReaderMode::Chapter,
            zoom: 60,
            fit_width: false,
            keep_aspect: true,
            skip_decimals: false,
        }
    }
}

impl ReaderPrefs {
    /// Corrige valores fora da faixa (vindos da interface).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.zoom = self.zoom.clamp(20, 100);
        self
    }
}
