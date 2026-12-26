// Ponte com o backend Rust. Os tipos espelham o que o serde gera em `crates/domain`.
import { invoke } from "@tauri-apps/api/core";

export type SourceId = "demonic_scans" | "webtoons" | "vortex_scans" | "rolia_scan";
export type SeriesStatus = "ongoing" | "completed" | "hiatus" | "dropped";
export type ReadingList = "plan_to_read" | "reading" | "following" | "completed" | "dropped";
export type ReleaseDate = { kind: "exact"; value: string } | { kind: "approximate"; value: string };

export interface LibraryEntry {
  id: number;
  source: SourceId;
  url: string;
  title: string;
  alt_titles: string[];
  cover_url: string | null;
  status: SeriesStatus | null;
  kind: string | null;
  list: ReadingList;
  /** Último capítulo lido até o fim. */
  last_read: number | null;
  /** Capítulo aberto por último. */
  current_chapter: number | null;
  latest_chapter: number | null;
  chapter_count: number;
  /** Quando um capítulo foi aberto pela última vez. */
  last_opened_at: string | null;
  /** Quando o mangá foi clicado por último (página da obra ou capítulo). */
  last_viewed_at: string | null;
  /** Quando um capítulo foi marcado como lido pela última vez. */
  last_read_at: string | null;
  /** Capítulos gratuitos depois do último lido. */
  unread_count: number;
  /** Primeiro capítulo gratuito depois do último lido. */
  next_unread: number | null;
  latest_release: ReleaseDate | null;
  comick_rating: number | null;
  comick_votes: number | null;
  added_at: string;
  updated_at: string;
  checked_at: string | null;
}

export interface ChapterInfo {
  number: number;
  title: string | null;
  url: string;
  released: ReleaseDate | null;
  locked: boolean;
}

export interface MangaDetail {
  entry: LibraryEntry;
  chapters: ChapterInfo[];
  /** Capítulos lidos um a um (abertos e lidos até o fim). */
  read: number[];
}

export interface ComickMeta {
  url: string | null;
  title: string | null;
  rating: number | null;
  rating_count: number | null;
  cover_url: string | null;
  /** Capas/artes usadas no fundo borrado. */
  gallery: string[];
}

export interface ChapterPages {
  chapter_url: string;
  images: string[];
  referer: string;
}

export type ReaderMode = "chapter" | "infinite";

export interface ReaderPrefs {
  mode: ReaderMode;
  /** Largura da coluna em % da janela (20–100). */
  zoom: number;
  fit_width: boolean;
  keep_aspect: boolean;
  /** Ao navegar, pula capítulos decimais (2.5, 2.1…): do 2 vai direto para o 3. */
  skip_decimals: boolean;
}

export interface ResolvedPrefs {
  prefs: ReaderPrefs;
  /** true = ajustes próprios deste mangá; false = padrão global. */
  custom: boolean;
}

export interface NewChapters {
  id: number;
  title: string;
  list: ReadingList;
  before: number | null;
  latest: number;
  unread: number;
}

export interface UpdateReport {
  checked: number;
  failed: [number, string][];
  new: NewChapters[];
  finished_at: string;
}

export interface UpdateStatus {
  running: boolean;
  last: UpdateReport | null;
  interval_minutes: number;
}

export interface AppSettings {
  /** Padrão do leitor para mangás sem ajustes próprios. */
  reader: ReaderPrefs;
  shortcuts: boolean;
  preload_images: number;
  cache_limit_mb: number;
  notifications: boolean;
  check_interval_minutes: number;
  /** Horas sem ler um mangá para apagar as páginas dele do cache (0 = nunca). */
  cache_ttl_hours: number;
  /** Avisa quando o cache não comporta o capítulo inteiro. */
  cache_warnings: boolean;
  /** Abre o app junto com o Windows. */
  start_with_windows: boolean;
  /** Aberto pelo Windows, vai direto para a bandeja (sem janela). */
  start_minimized: boolean;
}

export interface PrefetchReport {
  total: number;
  cached: number;
  failed: number;
  /** O cache não comporta o capítulo inteiro. */
  no_room: boolean;
}

export interface CacheStats {
  bytes: number;
  files: number;
  limit: number;
}

/** Erro vindo de um comando: `code` é estável, `message` é para exibir. */
export interface ApiError {
  code: string;
  message: string;
  /** Texto técnico opcional (mostrado recolhido). */
  details?: string;
}

export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as ApiError).message);
  return String(e);
}

export const api = {
  addManga: (url: string) => invoke<MangaDetail>("add_manga", { url }),
  listLibrary: () => invoke<LibraryEntry[]>("list_library"),
  getManga: (id: number) => invoke<MangaDetail>("get_manga", { id }),
  refreshManga: (id: number) => invoke<MangaDetail>("refresh_manga", { id }),
  removeManga: (id: number) => invoke<void>("remove_manga", { id }),
  markViewed: (id: number) => invoke<void>("mark_viewed", { id }),
  setList: (id: number, list: ReadingList) => invoke<void>("set_list", { id, list }),
  getComick: (id: number, force = false) => invoke<ComickMeta | null>("get_comick", { id, force }),
  linkComick: (id: number, url: string) => invoke<ComickMeta>("link_comick", { id, url }),
  chapterPages: (id: number, number: number) => invoke<ChapterPages>("chapter_pages", { id, number }),
  chapterPagesFallback: (id: number, number: number) =>
    invoke<ChapterPages>("chapter_pages_fallback", { id, number }),
  checkUpdatesNow: () => invoke<UpdateStatus>("check_updates_now"),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  openChapter: (id: number, number: number) => invoke<LibraryEntry>("open_chapter", { id, number }),
  finishChapter: (id: number, number: number) => invoke<LibraryEntry>("finish_chapter", { id, number }),
  /** Baixa o capítulo inteiro para o cache (as `urls` vêm de `chapterPages`). */
  prefetchChapter: (id: number, number: number, urls: string[]) =>
    invoke<PrefetchReport>("prefetch_chapter", { id, number, urls }),
  setChapterRead: (id: number, number: number, read: boolean) =>
    invoke<MangaDetail>("set_chapter_read", { id, number, read }),
  getReaderPrefs: (id: number) => invoke<ResolvedPrefs>("get_reader_prefs", { id }),
  setReaderPrefs: (id: number, prefs: ReaderPrefs | null) => invoke<ResolvedPrefs>("set_reader_prefs", { id, prefs }),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  switchSource: (id: number, url: string) => invoke<MangaDetail>("switch_source", { id, url }),
  cacheStats: () => invoke<CacheStats>("cache_stats"),
  clearCache: () => invoke<CacheStats>("clear_cache"),
};

export const SOURCE_NAMES: Record<SourceId, string> = {
  demonic_scans: "Demonic Scans",
  webtoons: "Webtoons",
  vortex_scans: "Vortex Scans",
  rolia_scan: "Rolia Scans",
};

export const STATUS_NAMES: Record<SeriesStatus, string> = {
  ongoing: "Em andamento",
  completed: "Completo",
  hiatus: "Em hiato",
  dropped: "Cancelado",
};

export const LIST_NAMES: Record<ReadingList, string> = {
  plan_to_read: "Pretendo ler",
  reading: "Lendo",
  following: "Acompanhando",
  completed: "Concluído",
  dropped: "Abandonado",
};

/** Parece uma URL que o usuário colou (para a barra de busca decidir entre filtrar e adicionar). */
export function looksLikeUrl(text: string): boolean {
  const t = text.trim();
  return /^https?:\/\//i.test(t) || /^(www\.)?[a-z0-9-]+\.[a-z]{2,}\//i.test(t);
}

export function formatChapter(n: number | null | undefined): string {
  if (n == null) return "—";
  return Number.isInteger(n) ? String(n) : n.toFixed(1);
}

export function formatRelease(r: ReleaseDate | null): string {
  if (!r) return "";
  const d = new Date(r.kind === "exact" ? `${r.value}T12:00:00` : r.value);
  const text = d.toLocaleDateString("pt-BR", { day: "2-digit", month: "short", year: "numeric" });
  return r.kind === "approximate" ? `~${text}` : text;
}

/** Data curta (cabe numa linha do painel): 25/01/2024. */
export function formatReleaseShort(r: ReleaseDate | null): string {
  if (!r) return "";
  const d = new Date(r.kind === "exact" ? `${r.value}T12:00:00` : r.value);
  const text = d.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit", year: "numeric" });
  return r.kind === "approximate" ? `~${text}` : text;
}

/**
 * Capítulos gratuitos em ordem crescente (ordem de leitura).
 * Com `skipDecimals`, os decimais (2.5) saem da lista — menos o `keep` (o capítulo que o
 * usuário abriu à mão), para o leitor não perder a posição.
 */
export function readableChapters(
  chapters: ChapterInfo[],
  opts: { skipDecimals?: boolean; keep?: number } = {},
): ChapterInfo[] {
  return chapters
    .filter((c) => !c.locked && (!opts.skipDecimals || Number.isInteger(c.number) || c.number === opts.keep))
    .sort((a, b) => a.number - b.number);
}

/** O que o botão principal abre: capítulo atual não terminado, o seguinte ao último lido, ou o primeiro. */
export function nextChapter(
  entry: LibraryEntry,
  chapters: ChapterInfo[],
  skipDecimals = false,
): { number: number; label: string } | null {
  const free = readableChapters(chapters, { skipDecimals, keep: entry.current_chapter ?? undefined });
  if (free.length === 0) return null;
  const cur = entry.current_chapter;
  if (cur != null && (entry.last_read == null || cur > entry.last_read) && free.some((c) => c.number === cur)) {
    return { number: cur, label: `Continuar · Cap. ${formatChapter(cur)}` };
  }
  if (entry.last_read == null) return { number: free[0].number, label: "Ler primeiro capítulo" };
  const next = free.find((c) => c.number > entry.last_read!);
  if (next) return { number: next.number, label: `Continuar · Cap. ${formatChapter(next.number)}` };
  const last = free[free.length - 1];
  return { number: last.number, label: `Reler último · Cap. ${formatChapter(last.number)}` };
}

export const readerPath = (id: number, number: number) => `/manga/${id}/ler/${number}`;

/** Data de lançamento em milissegundos (para ordenar); sem data = 0. */
export function releaseTime(r: ReleaseDate | null): number {
  if (!r) return 0;
  return new Date(r.kind === "exact" ? `${r.value}T12:00:00` : r.value).getTime();
}

/** Versão sem a lista de capítulos (cards da Home): capítulo atual não terminado, senão o próximo não lido. */
export function nextChapterNumber(entry: LibraryEntry): number | null {
  const cur = entry.current_chapter;
  if (cur != null && (entry.last_read == null || cur > entry.last_read)) return cur;
  return entry.next_unread ?? entry.latest_chapter;
}

/** Erros da fonte principal que valem tentar a reserva (site fora, bloqueio, página mudou). */
const FALLBACK_CODES = new Set(["source_unavailable", "blocked", "parse"]);

/**
 * Páginas de um capítulo com reserva: se a fonte principal falhar, avisa (toast) e tenta o
 * mesmo capítulo no Vortex Scans. Se também falhar, o erro diz que a fonte está indisponível.
 */
export async function loadPages(
  id: number,
  number: number,
  source: SourceId,
  notify: (text: string, kind?: "info" | "error" | "success") => void,
): Promise<ChapterPages> {
  try {
    return await api.chapterPages(id, number);
  } catch (e) {
    const code = (e as ApiError)?.code;
    if (!FALLBACK_CODES.has(code) || source === "vortex_scans") throw e;
    notify(`${SOURCE_NAMES[source]} não respondeu. Buscando no Vortex Scans…`);
    try {
      const pages = await api.chapterPagesFallback(id, number);
      notify(`Capítulo ${formatChapter(number)} carregado do Vortex Scans`, "success");
      return pages;
    } catch (e2) {
      throw {
        code: "fallback_unavailable",
        message: `Fonte indisponível: não consegui carregar o capítulo ${formatChapter(number)} nem no ${SOURCE_NAMES[source]} nem no Vortex Scans.`,
        details: `${SOURCE_NAMES[source]}: ${errorMessage(e)}\nVortex Scans: ${errorMessage(e2)}`,
      } satisfies ApiError;
    }
  }
}

/** Lidos mais recentemente primeiro; os nunca lidos depois, pela regra do clique/lançamento. */
export function byRecentRead(a: LibraryEntry, b: LibraryEntry): number {
  if (a.last_read_at && b.last_read_at) return b.last_read_at.localeCompare(a.last_read_at);
  if (a.last_read_at) return -1;
  if (b.last_read_at) return 1;
  return byRecentClick(a, b);
}

/** Clicados por último primeiro; os nunca clicados depois, do lançamento mais novo para o mais antigo. */
export function byRecentClick(a: LibraryEntry, b: LibraryEntry): number {
  if (a.last_viewed_at && b.last_viewed_at) return b.last_viewed_at.localeCompare(a.last_viewed_at);
  if (a.last_viewed_at) return -1;
  if (b.last_viewed_at) return 1;
  return releaseTime(b.latest_release) - releaseTime(a.latest_release);
}
