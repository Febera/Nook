//! Portas: o que a aplicação espera do mundo externo.
//!
//! Usamos `async_trait` porque precisamos de `dyn ChapterSource` (lista de fontes
//! escolhida em tempo de execução), e `async fn` nativo em trait ainda não é
//! compatível com `dyn`.

use std::sync::Arc;

use async_trait::async_trait;
use url::Url;

use crate::{
    AppSettings, ChapterInfo, ChapterNumber, ChapterPages, ComickLink, ComickMeta, LibraryEntry, MangaId, ReaderPrefs,
    ReadingList, RepoError, SeriesInfo, SourceError, SourceId,
};

#[async_trait]
pub trait ChapterSource: Send + Sync {
    fn id(&self) -> SourceId;

    /// Esta fonte reconhece a URL (página da obra ou capítulo)?
    fn handles(&self, url: &Url) -> bool;

    /// Página da obra: título, capa, status e lista de capítulos.
    async fn series(&self, url: &Url) -> Result<SeriesInfo, SourceError>;

    /// Imagens de um capítulo, em ordem.
    async fn pages(&self, chapter_url: &Url) -> Result<ChapterPages, SourceError>;

    /// Procura a obra pelo título (usado pela reserva). `Ok(None)` = não achou.
    /// Fontes que não suportam busca devolvem `Ok(None)`.
    async fn find_by_title(&self, _titles: &[String]) -> Result<Option<SeriesInfo>, SourceError> {
        Ok(None)
    }
}

#[async_trait]
pub trait MetadataProvider: Send + Sync {
    /// Metadados de uma página conhecida do provedor.
    async fn metadata(&self, url: &Url) -> Result<ComickMeta, SourceError>;

    /// Casamento automático por título. Devolve a URL da melhor correspondência.
    async fn find_by_title(&self, titles: &[String]) -> Result<Option<Url>, SourceError>;
}

/// Escolhe a fonte de capítulos pela URL ou pelo identificador.
pub trait SourceResolver: Send + Sync {
    fn for_url(&self, url: &Url) -> Result<Arc<dyn ChapterSource>, SourceError>;
    fn get(&self, id: SourceId) -> Arc<dyn ChapterSource>;
}

/// Persistência da biblioteca (metadados e progresso; nunca imagens).
#[async_trait]
pub trait LibraryRepository: Send + Sync {
    /// Insere a obra ou atualiza os metadados de uma que já existe (mesma URL),
    /// substituindo a lista de capítulos. Lista e progresso do usuário são preservados.
    async fn upsert_series(&self, series: &SeriesInfo) -> Result<MangaId, RepoError>;

    async fn list(&self) -> Result<Vec<LibraryEntry>, RepoError>;

    /// Obra e capítulos (mais novo primeiro).
    async fn get(&self, id: MangaId) -> Result<Option<(LibraryEntry, Vec<ChapterInfo>)>, RepoError>;

    async fn find_by_url(&self, url: &Url) -> Result<Option<MangaId>, RepoError>;

    async fn remove(&self, id: MangaId) -> Result<(), RepoError>;

    /// Troca a lista do mangá (escolha manual do usuário).
    async fn set_list(&self, id: MangaId, list: ReadingList) -> Result<(), RepoError>;

    async fn comick_link(&self, id: MangaId) -> Result<Option<ComickLink>, RepoError>;

    async fn save_comick_link(&self, id: MangaId, link: &ComickLink) -> Result<(), RepoError>;

    /// Marca que o usuário clicou no mangá agora (ordem "clicado por último" do Início).
    async fn mark_viewed(&self, id: MangaId) -> Result<(), RepoError>;

    /// Grava o capítulo aberto agora (também conta como clique no mangá).
    async fn set_current_chapter(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError>;

    /// Marca este capítulo como lido (só ele). `LibraryEntry::last_read` é o maior lido.
    async fn mark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError>;

    /// Tira a marca de lido deste capítulo.
    async fn unmark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError>;

    /// Capítulos lidos, em ordem crescente.
    async fn read_chapters(&self, id: MangaId) -> Result<Vec<ChapterNumber>, RepoError>;

    async fn reader_prefs(&self, id: MangaId) -> Result<Option<ReaderPrefs>, RepoError>;

    /// Troca a fonte de um mangá que já existe (nova URL e capítulos), mantendo lista,
    /// progresso, vínculo do comick e ajustes. Erro se a URL nova já for de outro mangá.
    async fn switch_source(&self, id: MangaId, series: &SeriesInfo) -> Result<(), RepoError>;

    /// Configurações globais (`None` = nunca salvas → padrão).
    async fn settings(&self) -> Result<Option<AppSettings>, RepoError>;

    async fn save_settings(&self, settings: &AppSettings) -> Result<(), RepoError>;

    /// `None` apaga os ajustes do mangá (volta ao padrão global).
    async fn save_reader_prefs(&self, id: MangaId, prefs: Option<&ReaderPrefs>) -> Result<(), RepoError>;
}

/// Imagem servida pelo cache.
#[derive(Debug, Clone)]
pub struct StoredImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Cache de imagens (capas e páginas) em disco, com limite de tamanho.
#[async_trait]
pub trait ImageStore: Send + Sync {
    /// Devolve do cache ou baixa da origem (com o Referer certo) e guarda.
    async fn get(&self, url: &Url) -> Result<StoredImage, SourceError>;
}
