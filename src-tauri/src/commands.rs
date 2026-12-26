//! Comandos chamados pelo frontend via `invoke`. Erros chegam como `{ code, message }`.

use application::AppError;
use application::reader::ResolvedPrefs;
use domain::{
    AppSettings, ChapterInfo, ChapterNumber, ChapterPages, ComickMeta, LibraryEntry, MangaId, ReaderPrefs, ReadingList,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use url::Url;

use crate::startup;
use crate::state::AppState;
use crate::updater::{self, UpdateGuard, UpdateStatus};

#[derive(Serialize)]
pub struct MangaDetail {
    pub entry: LibraryEntry,
    pub chapters: Vec<ChapterInfo>,
    /// Capítulos lidos (✓ na lista).
    pub read: Vec<ChapterNumber>,
}

/// Junta obra + capítulos com os capítulos lidos.
async fn detail(state: &AppState, (entry, chapters): (LibraryEntry, Vec<ChapterInfo>)) -> Res<MangaDetail> {
    let read = state.library.read_chapters(entry.id).await?;
    Ok(MangaDetail { entry, chapters, read })
}

#[derive(Serialize)]
pub struct CacheStatsDto {
    pub bytes: u64,
    pub files: usize,
    pub limit: u64,
}

#[derive(Serialize)]
pub struct PrefetchDto {
    pub total: usize,
    pub cached: usize,
    pub failed: usize,
    /// O cache não comporta o capítulo inteiro (o frontend mostra o aviso).
    pub no_room: bool,
}

/// Páginas baixadas ao mesmo tempo quando um capítulo é carregado por inteiro.
const PREFETCH_CONCURRENCY: usize = 4;

type Res<T> = Result<T, AppError>;

#[tauri::command]
pub async fn add_manga(state: State<'_, AppState>, url: String) -> Res<MangaDetail> {
    detail(&state, state.library.add_by_url(&url).await?).await
}

#[tauri::command]
pub async fn list_library(state: State<'_, AppState>) -> Res<Vec<LibraryEntry>> {
    state.library.list().await
}

#[tauri::command]
pub async fn get_manga(state: State<'_, AppState>, id: MangaId) -> Res<MangaDetail> {
    detail(&state, state.library.get(id).await?).await
}

#[tauri::command]
pub async fn refresh_manga(state: State<'_, AppState>, id: MangaId) -> Res<MangaDetail> {
    detail(&state, state.library.refresh(id).await?).await
}

#[tauri::command]
pub async fn remove_manga(state: State<'_, AppState>, id: MangaId) -> Res<()> {
    state.library.remove(id).await?;
    state.images.purge_manga(id); // as páginas dele não servem mais
    Ok(())
}

#[tauri::command]
pub async fn mark_viewed(state: State<'_, AppState>, id: MangaId) -> Res<()> {
    state.library.mark_viewed(id).await
}

#[tauri::command]
pub async fn set_list(state: State<'_, AppState>, id: MangaId, list: ReadingList) -> Res<()> {
    state.library.set_list(id, list).await
}

/// Nota, votos e imagens do comick. `force` ignora o cache de 7 dias.
#[tauri::command]
pub async fn get_comick(state: State<'_, AppState>, id: MangaId, force: Option<bool>) -> Res<Option<ComickMeta>> {
    state.library.comick(id, force.unwrap_or(false)).await
}

#[tauri::command]
pub async fn link_comick(state: State<'_, AppState>, id: MangaId, url: String) -> Res<ComickMeta> {
    state.library.link_comick(id, &url).await
}

#[tauri::command]
pub async fn chapter_pages(state: State<'_, AppState>, id: MangaId, number: ChapterNumber) -> Res<ChapterPages> {
    state.library.pages(id, number).await
}

/// Reserva: o mesmo capítulo no vortexscans (chamado depois que a fonte principal falha).
#[tauri::command]
pub async fn chapter_pages_fallback(
    state: State<'_, AppState>,
    id: MangaId,
    number: ChapterNumber,
) -> Res<ChapterPages> {
    state.library.pages_fallback(id, number).await
}

/// Botão "Verificar agora". Se já houver uma verificação rodando, só devolve o estado.
#[tauri::command]
pub async fn check_updates_now(app: AppHandle, guard: State<'_, UpdateGuard>) -> Res<UpdateStatus> {
    updater::run(&app).await?;
    Ok(guard.status())
}

#[tauri::command]
pub fn update_status(guard: State<'_, UpdateGuard>) -> UpdateStatus {
    guard.status()
}

#[tauri::command]
pub async fn open_chapter(state: State<'_, AppState>, id: MangaId, number: ChapterNumber) -> Res<LibraryEntry> {
    let entry = state.library.open_chapter(id, number).await?;
    state.trim_cache_behind(id, number).await;
    Ok(entry)
}

/// Baixa o capítulo inteiro para o cache de uma vez (o leitor chama assim que recebe a lista de
/// páginas). `urls` são as imagens já listadas por `chapter_pages`.
#[tauri::command]
pub async fn prefetch_chapter(
    state: State<'_, AppState>,
    id: MangaId,
    number: ChapterNumber,
    urls: Vec<String>,
) -> Res<PrefetchDto> {
    let urls: Vec<Url> = urls
        .iter()
        .filter_map(|u| Url::parse(u).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .collect();
    let keep_from = state.cache_boundary(id, number).await;
    let r = state
        .images
        .prefetch_chapter(id, number, keep_from, &urls, PREFETCH_CONCURRENCY)
        .await;
    Ok(PrefetchDto {
        total: r.total,
        cached: r.cached,
        failed: r.failed,
        no_room: r.no_room,
    })
}

#[tauri::command]
pub async fn finish_chapter(state: State<'_, AppState>, id: MangaId, number: ChapterNumber) -> Res<LibraryEntry> {
    state.library.finish_chapter(id, number).await
}

/// Botão do olho: marca/desmarca um capítulo como lido. Devolve a obra atualizada.
#[tauri::command]
pub async fn set_chapter_read(
    state: State<'_, AppState>,
    id: MangaId,
    number: ChapterNumber,
    read: bool,
) -> Res<MangaDetail> {
    state.library.set_chapter_read(id, number, read).await?;
    detail(&state, state.library.get(id).await?).await
}

#[tauri::command]
pub async fn get_reader_prefs(state: State<'_, AppState>, id: MangaId) -> Res<ResolvedPrefs> {
    state.library.reader_prefs(id).await
}

/// `prefs = null` restaura o padrão.
#[tauri::command]
pub async fn set_reader_prefs(
    state: State<'_, AppState>,
    id: MangaId,
    prefs: Option<ReaderPrefs>,
) -> Res<ResolvedPrefs> {
    state.library.save_reader_prefs(id, prefs).await
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Res<AppSettings> {
    state.library.settings().await
}

/// Salva e aplica na hora: limite do cache e intervalo da verificação.
#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    guard: State<'_, UpdateGuard>,
    settings: AppSettings,
) -> Res<AppSettings> {
    let saved = state.library.save_settings(settings).await?;
    state.images.set_limit(saved.cache_limit_bytes());
    guard.set_interval(saved.check_interval_minutes);
    state.purge_idle_cache(saved.cache_ttl_hours);
    startup::apply_autostart(&app, saved.start_with_windows);
    Ok(saved)
}

/// Troca a fonte do mangá pela obra desta URL (outra fonte suportada).
#[tauri::command]
pub async fn switch_source(state: State<'_, AppState>, id: MangaId, url: String) -> Res<MangaDetail> {
    detail(&state, state.library.switch_source(id, &url).await?).await
}

#[tauri::command]
pub fn cache_stats(state: State<'_, AppState>) -> CacheStatsDto {
    let s = state.images.stats();
    CacheStatsDto {
        bytes: s.bytes,
        files: s.files,
        limit: s.limit,
    }
}

#[tauri::command]
pub fn clear_cache(state: State<'_, AppState>) -> CacheStatsDto {
    if let Err(e) = state.images.clear() {
        tracing::warn!(error = %e, "falha ao limpar o cache");
    }
    cache_stats(state)
}
