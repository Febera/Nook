import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import {
  api,
  errorMessage,
  formatChapter,
  LIST_NAMES,
  readableChapters,
  readerPath,
  type ChapterInfo,
  type LibraryEntry,
  type MangaDetail,
  type ReaderPrefs,
  type ResolvedPrefs,
  type ApiError,
  type SourceId,
  loadPages,
} from "../lib/api";
import { imageSrc } from "../lib/img";
import { toast } from "../lib/toast";
import { useInView } from "../lib/useInView";
import { useSettings } from "../lib/settings";
import { ReaderFab } from "../components/reader/ReaderFab";
import { ReaderImage } from "../components/reader/ReaderImage";

/** Conta como lido quando o fim da última página fica a meia tela de distância. */
const FINISH_MARGIN = "0px 0px 50% 0px";

export function ReaderPage() {
  const params = useParams();
  const id = Number(params.id);
  const start = Number(params.number);
  const qc = useQueryClient();

  const detail = useQuery({ queryKey: ["manga", id], queryFn: () => api.getManga(id) });
  const prefsQ = useQuery({ queryKey: ["reader-prefs", id], queryFn: () => api.getReaderPrefs(id) });

  const savePrefs = useMutation({
    mutationFn: (prefs: ReaderPrefs | null) => api.setReaderPrefs(id, prefs),
    onMutate: (prefs) => {
      // Atualiza na hora (otimista); o retorno do Rust confirma.
      if (prefs) qc.setQueryData<ResolvedPrefs>(["reader-prefs", id], { prefs, custom: true });
    },
    onSuccess: (r) => qc.setQueryData(["reader-prefs", id], r),
    onError: (e) => toast(errorMessage(e), "error"),
  });

  const progress = useProgress(id);

  if (detail.isLoading || prefsQ.isLoading) return <p className="p-6 text-muted">Carregando…</p>;
  if (detail.error || !detail.data) return <p className="p-6 text-red-400">{errorMessage(detail.error)}</p>;
  if (prefsQ.error || !prefsQ.data) return <p className="p-6 text-red-400">{errorMessage(prefsQ.error)}</p>;

  const prefs = prefsQ.data.prefs;
  // "Ignorar capítulos decimais": do 2 vai para o 3 (um decimal aberto à mão continua na lista).
  const chapters = readableChapters(detail.data.chapters, { skipDecimals: prefs.skip_decimals, keep: start });
  const Reader = prefs.mode === "chapter" ? ChapterReader : InfiniteReader;

  return (
    <div className="flow-root min-h-screen bg-black">
      <Reader
        // Trocar de modo ou de capítulo inicial recomeça o leitor do topo.
        key={`${prefs.mode}-${start}`}
        entry={detail.data.entry}
        chapters={chapters}
        start={start}
        prefs={prefs}
        progress={progress}
      />
      <ReaderFab
        resolved={prefsQ.data}
        onChange={(p) => savePrefs.mutate(p)}
        onReset={() => savePrefs.mutate(null)}
      />
    </div>
  );
}

interface ReaderProps {
  entry: LibraryEntry;
  chapters: ChapterInfo[];
  start: number;
  prefs: ReaderPrefs;
  progress: Progress;
}

/* ---------------- progresso ---------------- */

interface Progress {
  /** Capítulo aberto (vira o atual e pode mudar a lista). Só envia uma vez por capítulo. */
  open: (n: number) => void;
  /** Chegou ao fim do capítulo. Só envia uma vez por capítulo. */
  finish: (n: number) => void;
}

function useProgress(id: number): Progress {
  const qc = useQueryClient();
  const opened = useRef<number | null>(null);
  const finished = useRef(new Set<number>());

  const apply = useCallback(
    (entry: LibraryEntry, verb: string, n: number) => {
      const before = qc.getQueryData<MangaDetail>(["manga", id])?.entry.list;
      qc.setQueryData<MangaDetail>(["manga", id], (old) =>
        old
          ? { ...old, entry, read: verb === "lido" && !old.read.includes(n) ? [...old.read, n] : old.read }
          : old,
      );
      qc.invalidateQueries({ queryKey: ["library"] });
      if (before && before !== entry.list) toast(`Movido para "${LIST_NAMES[entry.list]}"`);
      console.debug(`[leitor] ${verb} ${n}`);
    },
    [qc, id],
  );

  const open = useCallback(
    (n: number) => {
      if (opened.current === n) return;
      opened.current = n;
      api
        .openChapter(id, n)
        .then((e) => apply(e, "aberto", n))
        .catch((e) => toast(errorMessage(e), "error"));
    },
    [id, apply],
  );

  const finish = useCallback(
    (n: number) => {
      if (finished.current.has(n)) return;
      finished.current.add(n);
      api
        .finishChapter(id, n)
        .then((e) => apply(e, "lido", n))
        .catch((e) => toast(errorMessage(e), "error"));
    },
    [id, apply],
  );

  return useMemo(() => ({ open, finish }), [open, finish]);
}

function pagesQuery(id: number, n: number, source: SourceId) {
  return {
    queryKey: ["pages", id, n],
    queryFn: () => loadPages(id, n, source, toast),
    staleTime: 10 * 60_000,
    // A reserva já é a nova tentativa; repetir só duplicaria os avisos.
    retry: false,
  } as const;
}

function usePages(id: number, n: number | undefined, source: SourceId) {
  return useQuery({ ...pagesQuery(id, n ?? 0, source), enabled: n != null });
}

/**
 * Carrega o capítulo inteiro no cache assim que a lista de páginas chega, para não haver
 * carregamento no meio da leitura. Se o cache não comporta o capítulo, avisa (uma vez por
 * capítulo), a menos que os avisos estejam desligados nas Configurações.
 */
function usePrefetch(id: number, n: number, images: string[] | undefined) {
  const warn = useRef(true);
  warn.current = useSettings().data?.cache_warnings ?? true;
  const warned = useRef(new Set<number>());

  useEffect(() => {
    if (!images || images.length === 0) return;
    api
      .prefetchChapter(id, n, images)
      .then((r) => {
        if (!r.no_room || !warn.current || warned.current.has(n)) return;
        warned.current.add(n);
        toast("Espaço no cache indisponível para carregar todo o capítulo");
      })
      .catch((e) => console.debug("[cache] não consegui carregar o capítulo inteiro", e));
  }, [id, n, images]);
}

function neighbors(chapters: ChapterInfo[], n: number) {
  const i = chapters.findIndex((c) => c.number === n);
  return { prev: i > 0 ? chapters[i - 1] : undefined, next: i >= 0 ? chapters[i + 1] : undefined, index: i };
}

function columnStyle(prefs: ReaderPrefs): React.CSSProperties {
  return { width: prefs.fit_width ? "100%" : `${prefs.zoom}%` };
}

/* ---------------- barra do topo ---------------- */

/**
 * Barra flutuante: some ao rolar e volta (ou some) a cada clique na tela.
 * Layout em 3 colunas iguais nas pontas, então o bloco do meio fica realmente centralizado.
 */
function ReaderBar({
  entry,
  chapters,
  current,
  onGo,
}: {
  entry: LibraryEntry;
  chapters: ChapterInfo[];
  current: number;
  onGo: (n: number) => void;
}) {
  const [visible, setVisible] = useState(true);
  const { prev, next, index } = neighbors(chapters, current);

  useEffect(() => {
    let lastY = window.scrollY;
    function onScroll() {
      const y = window.scrollY;
      if (Math.abs(y - lastY) > 4) setVisible(false);
      lastY = y;
    }
    function onClick(e: MouseEvent) {
      // Cliques em botões, links, campos e no painel de ajustes não contam.
      if ((e.target as HTMLElement).closest("button, a, select, input, label, [data-no-toggle]")) return;
      setVisible((v) => !v);
    }
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("scroll", onScroll);
      window.removeEventListener("click", onClick);
    };
  }, []);

  const btn = "rounded-md border border-line bg-panel px-3 py-1 text-sm hover:border-accent disabled:opacity-30";
  return (
    <header
      data-no-toggle
      className={`fixed inset-x-0 top-0 z-30 grid grid-cols-[1fr_auto_1fr] items-center gap-4 border-b border-white/5 bg-black/85 px-5 py-2 text-sm backdrop-blur transition-transform duration-200 ${visible ? "translate-y-0" : "-translate-y-full"}`}
    >
      <Link
        to={`/manga/${entry.id}`}
        className="min-w-0 justify-self-start truncate text-muted hover:text-white"
        title="Voltar para a obra"
      >
        ← {entry.title}
      </Link>
      <div className="flex items-center gap-2">
        <button className={btn} disabled={!prev} onClick={() => prev && onGo(prev.number)} title="Anterior (←)">
          ← Anterior
        </button>
        <select
          value={current}
          onChange={(e) => onGo(Number(e.target.value))}
          className="cursor-pointer appearance-none rounded-md border border-line bg-panel px-3 py-1 text-center text-sm outline-none hover:border-accent"
        >
          {[...chapters].reverse().map((c) => (
            <option key={c.number} value={c.number}>
              Capítulo {formatChapter(c.number)}
            </option>
          ))}
        </select>
        <button className={btn} disabled={!next} onClick={() => next && onGo(next.number)} title="Próximo (→)">
          Próximo →
        </button>
      </div>
      <span className="justify-self-end text-xs text-muted tabular-nums">
        {index + 1} / {chapters.length}
      </span>
    </header>
  );
}

/** Rodapé de cada capítulo: fim + anterior/próximo. */
function ChapterEnd({
  chapters,
  number,
  onGo,
}: {
  chapters: ChapterInfo[];
  number: number;
  onGo: (n: number) => void;
}) {
  const { prev, next } = neighbors(chapters, number);
  const btn = "rounded-lg border border-line bg-panel px-4 py-2 text-sm hover:border-accent disabled:opacity-30";
  return (
    <div className="flex flex-col items-center gap-3 py-10">
      <span className="text-xs text-muted">
        {next
          ? `Fim do capítulo ${formatChapter(number)}`
          : `Fim do capítulo ${formatChapter(number)} · último disponível`}
      </span>
      <div className="flex gap-3">
        <button className={btn} disabled={!prev} onClick={() => prev && onGo(prev.number)}>
          ← Anterior
        </button>
        <button className={btn} disabled={!next} onClick={() => next && onGo(next.number)}>
          Próximo →
        </button>
      </div>
    </div>
  );
}

function PagesError({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  const details = (error as ApiError | undefined)?.details;
  return (
    <div className="mx-auto my-24 max-w-md text-center text-sm">
      <p className="text-red-400">{errorMessage(error)}</p>
      {details && (
        <details className="mt-3 text-left text-xs text-muted">
          <summary className="cursor-pointer text-center">Detalhes técnicos</summary>
          <pre className="mt-2 whitespace-pre-wrap break-words rounded-md bg-panel p-3">{details}</pre>
        </details>
      )}
      <button onClick={onRetry} className="mt-4 rounded-md border border-line px-3 py-1.5 hover:border-accent">
        Tentar de novo
      </button>
    </div>
  );
}

/* ---------------- modo capítulo ---------------- */

function ChapterReader({ entry, chapters, start, prefs, progress }: ReaderProps) {
  const navigate = useNavigate();
  const settings = useSettings().data;
  const shortcuts = settings?.shortcuts ?? true;
  const preload = settings?.preload_images ?? 3;
  const qc = useQueryClient();
  const { prev, next } = neighbors(chapters, start);
  const pages = usePages(entry.id, start, entry.source);
  usePrefetch(entry.id, start, pages.data?.images);

  const go = useCallback(
    (n: number) => navigate(readerPath(entry.id, n), { replace: true }),
    [navigate, entry.id],
  );

  useEffect(() => {
    window.scrollTo(0, 0);
    progress.open(start);
  }, [start, progress]);

  useEffect(() => {
    if (!shortcuts) return;
    function onKey(e: KeyboardEvent) {
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (e.key === "ArrowLeft" && prev) go(prev.number);
      if (e.key === "ArrowRight" && next) go(next.number);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [prev, next, go, shortcuts]);

  // Perto do fim: busca a lista do próximo capítulo e as primeiras páginas dele.
  const preloadRef = useInView<HTMLDivElement>(
    () => {
      if (!next || preload === 0) return;
      qc.prefetchQuery(pagesQuery(entry.id, next.number, entry.source))
        .then(() => {
          const data = qc.getQueryData<{ images: string[] }>(["pages", entry.id, next.number]);
          data?.images.slice(0, preload).forEach((u) => (new Image().src = imageSrc(u)));
        });
    },
    "2500px",
    !!pages.data,
  );
  const endRef = useInView<HTMLDivElement>(() => progress.finish(start), FINISH_MARGIN, !!pages.data);

  return (
    <>
      <ReaderBar entry={entry} chapters={chapters} current={start} onGo={go} />
      {pages.isLoading && <p className="py-32 text-center text-sm text-muted">Buscando páginas…</p>}
      {pages.error && <PagesError error={pages.error} onRetry={() => pages.refetch()} />}
      {pages.data && (
        <>
          <div className="mx-auto" style={columnStyle(prefs)}>
            {pages.data.images.map((url, i) => (
              <ReaderImage key={url} url={url} index={i} prefs={prefs} />
            ))}
            <div ref={preloadRef} />
            <div ref={endRef} className="h-px" />
          </div>
          <ChapterEnd chapters={chapters} number={start} onGo={go} />
        </>
      )}
    </>
  );
}

/* ---------------- modo rolagem infinita ---------------- */

function InfiniteReader({ entry, chapters, start, prefs, progress }: ReaderProps) {
  const navigate = useNavigate();
  const shortcuts = useSettings().data?.shortcuts ?? true;
  const [loaded, setLoaded] = useState<number[]>([start]);
  const [current, setCurrent] = useState(start);
  const blocks = useRef(new Map<number, HTMLElement>());
  const last = loaded[loaded.length - 1];
  const nextToLoad = neighbors(chapters, last).next;
  // Só emenda o próximo depois que as páginas do último já chegaram (senão a sentinela fica
  // perto da tela e carregaria vários capítulos de uma vez).
  const lastPages = usePages(entry.id, last, entry.source);

  useEffect(() => {
    window.scrollTo(0, 0);
  }, []);

  useEffect(() => progress.open(current), [current, progress]);

  // Capítulo atual = o que está cruzando o meio da tela.
  useEffect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) setCurrent(Number((e.target as HTMLElement).dataset.chapter));
        }
      },
      { rootMargin: "-50% 0px -50% 0px" },
    );
    blocks.current.forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, [loaded]);

  const scrollToChapter = useCallback(
    (n: number) => {
      const el = blocks.current.get(n);
      if (el) el.scrollIntoView({ behavior: "smooth" });
      else navigate(readerPath(entry.id, n), { replace: true }); // fora do que está carregado: recomeça dali
    },
    [navigate, entry.id],
  );

  useEffect(() => {
    if (!shortcuts) return;
    function onKey(e: KeyboardEvent) {
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      const { prev: p, next: n } = neighbors(chapters, current);
      if (e.key === "ArrowLeft" && p) scrollToChapter(p.number);
      if (e.key === "ArrowRight" && n) scrollToChapter(n.number);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [chapters, current, scrollToChapter, shortcuts]);

  return (
    <>
      <ReaderBar entry={entry} chapters={chapters} current={current} onGo={scrollToChapter} />
      {loaded.map((n) => (
        <ChapterBlock
          key={n}
          id={entry.id}
          source={entry.source}
          number={n}
          prefs={prefs}
          chapters={chapters}
          onGo={scrollToChapter}
          onFinish={progress.finish}
          register={(el) => (el ? blocks.current.set(n, el) : blocks.current.delete(n))}
        />
      ))}
      <LoadMore
        key={last}
        enabled={!!nextToLoad && !!lastPages.data}
        onLoad={() => nextToLoad && setLoaded((l) => (l.includes(nextToLoad.number) ? l : [...l, nextToLoad.number]))}
      />
    </>
  );
}

function ChapterBlock({
  id,
  source,
  number,
  prefs,
  chapters,
  onGo,
  onFinish,
  register,
}: {
  id: number;
  source: SourceId;
  number: number;
  prefs: ReaderPrefs;
  chapters: ChapterInfo[];
  onGo: (n: number) => void;
  onFinish: (n: number) => void;
  register: (el: HTMLElement | null) => void;
}) {
  const pages = usePages(id, number, source);
  usePrefetch(id, number, pages.data?.images);
  const endRef = useInView<HTMLDivElement>(() => onFinish(number), FINISH_MARGIN, !!pages.data);

  return (
    <section ref={register} data-chapter={number}>
      {pages.isLoading && <p className="py-32 text-center text-sm text-muted">Buscando páginas…</p>}
      {pages.error && <PagesError error={pages.error} onRetry={() => pages.refetch()} />}
      {pages.data && (
        <div className="mx-auto" style={columnStyle(prefs)}>
          {pages.data.images.map((url, i) => (
            <ReaderImage key={url} url={url} index={i} prefs={prefs} />
          ))}
          <div ref={endRef} className="h-px" />
        </div>
      )}
      {pages.data && <ChapterEnd chapters={chapters} number={number} onGo={onGo} />}
    </section>
  );
}

/** Sentinela: ao chegar perto do fim do último capítulo carregado, emenda o próximo. */
function LoadMore({ enabled, onLoad }: { enabled: boolean; onLoad: () => void }) {
  const ref = useInView<HTMLDivElement>(onLoad, "2500px", enabled);
  return <div ref={ref} className="h-px" />;
}
