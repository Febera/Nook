import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import {
  api,
  errorMessage,
  formatChapter,
  formatRelease,
  formatReleaseShort,
  LIST_NAMES,
  nextChapter,
  readerPath,
  SOURCE_NAMES,
  STATUS_NAMES,
  type ChapterInfo,
  type ComickMeta,
  type LibraryEntry,
  type ReadingList,
} from "../lib/api";
import { imageSrc } from "../lib/img";
import { toast } from "../lib/toast";
import { CachedImage } from "../components/CachedImage";

const BACKDROP_IMAGES = 6;

/** Capa e informações à esquerda (fixas ao rolar), capítulos no centro, fundo borrado do comick no topo. */
export function MangaPage() {
  const id = Number(useParams().id);
  const { data, isLoading, error } = useQuery({ queryKey: ["manga", id], queryFn: () => api.getManga(id) });

  // Sempre abre no topo (o navegador mantém a rolagem de onde você veio, ex.: fim de um capítulo).
  useLayoutEffect(() => {
    window.scrollTo(0, 0);
  }, [id]);

  // Conta como "clicado por último" (ordem do Início).
  const qc = useQueryClient();
  useEffect(() => {
    api
      .markViewed(id)
      .then(() => qc.invalidateQueries({ queryKey: ["library"] }))
      .catch(() => {});
  }, [id, qc]);
  // O comick vem separado: a página aparece na hora e o fundo/nota chegam depois.
  const comick = useQuery({
    queryKey: ["comick", id],
    queryFn: () => api.getComick(id),
    enabled: !!data,
    staleTime: Infinity,
    retry: false,
  });

  if (isLoading) return <p className="p-6 text-muted">Carregando…</p>;
  if (error || !data) return <p className="p-6 text-red-400">{errorMessage(error)}</p>;

  const gallery = comick.data?.gallery.length ? comick.data.gallery : data.entry.cover_url ? [data.entry.cover_url] : [];

  return (
    <div className="relative">
      <Backdrop images={gallery.slice(0, BACKDROP_IMAGES)} />
      <main className="relative mx-auto grid max-w-6xl grid-cols-[260px_minmax(0,1fr)] gap-10 px-6 pt-28 pb-12">
        <InfoColumn entry={data.entry} chapters={data.chapters} comick={comick} />
        <ChapterList entry={data.entry} chapters={data.chapters} read={data.read} />
      </main>
    </div>
  );
}

/** Faixa com várias capas lado a lado, borradas, sumindo no fundo da página. */
function Backdrop({ images }: { images: string[] }) {
  return (
    <div className="pointer-events-none absolute inset-x-0 top-0 h-96 overflow-hidden">
      <div className="flex h-full scale-110 opacity-50 blur-2xl">
        {images.map((url) => (
          <img
            key={url}
            src={imageSrc(url)}
            alt=""
            className="h-full min-w-0 flex-1 object-cover"
            onError={(e) => (e.currentTarget.style.display = "none")}
          />
        ))}
      </div>
      <div className="absolute inset-0 bg-gradient-to-b from-bg/10 via-bg/60 to-bg" />
    </div>
  );
}

function InfoColumn({
  entry,
  chapters,
  comick,
}: {
  entry: LibraryEntry;
  chapters: ChapterInfo[];
  comick: { data?: ComickMeta | null; isLoading: boolean; error: unknown };
}) {
  const navigate = useNavigate();
  const qc = useQueryClient();
  const prefs = useQuery({ queryKey: ["reader-prefs", entry.id], queryFn: () => api.getReaderPrefs(entry.id) });
  const next = nextChapter(entry, chapters, prefs.data?.prefs.skip_decimals);
  const latest = chapters.find((c) => !c.locked);

  const refresh = useMutation({
    mutationFn: async () => {
      const d = await api.refreshManga(entry.id);
      // Atualizar também renova nota/votos/capas (ignora o cache de 7 dias).
      const meta = await api.getComick(entry.id, true).catch(() => undefined);
      return { d, meta };
    },
    onSuccess: ({ d, meta }) => {
      qc.setQueryData(["manga", entry.id], d);
      if (meta !== undefined) qc.setQueryData(["comick", entry.id], meta);
      qc.invalidateQueries({ queryKey: ["library"] });
      toast(`Atualizado: ${d.chapters.length} capítulos`, "success");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  const remove = useMutation({
    mutationFn: () => api.removeManga(entry.id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["library"] });
      qc.removeQueries({ queryKey: ["manga", entry.id] });
      qc.removeQueries({ queryKey: ["comick", entry.id] });
      toast("Removido da biblioteca");
      navigate("/");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  const setList = useMutation({
    mutationFn: (list: ReadingList) => api.setList(entry.id, list),
    onSuccess: (_, list) => {
      qc.setQueryData(["manga", entry.id], (old: { entry: LibraryEntry; chapters: ChapterInfo[] } | undefined) =>
        old ? { ...old, entry: { ...old.entry, list } } : old,
      );
      qc.invalidateQueries({ queryKey: ["library"] });
      toast(`Movido para "${LIST_NAMES[list]}"`);
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  return (
    <aside className="no-scrollbar sticky top-20 max-h-[calc(100vh-6rem)] self-start overflow-y-auto pb-2">
      <CachedImage url={entry.cover_url} alt={entry.title} className="aspect-[2/3] w-full rounded-xl shadow-2xl ring-1 ring-line" />

      <h1 className="mt-4 text-xl font-bold leading-tight">{entry.title}</h1>
      {entry.alt_titles.length > 0 && (
        <p className="mt-1 line-clamp-3 text-xs text-muted" title={entry.alt_titles.join("\n")}>
          {entry.alt_titles.join(" · ")}
        </p>
      )}

      <button
        disabled={!next}
        onClick={() => next && navigate(readerPath(entry.id, next.number))}
        className="mt-4 w-full rounded-lg bg-accent px-3 py-2.5 text-sm font-semibold text-white hover:bg-accent-hover disabled:opacity-50"
      >
        {next ? next.label : "Nenhum capítulo gratuito"}
      </button>

      <div className="relative mt-2">
        <select
          value={entry.list}
          onChange={(e) => setList.mutate(e.target.value as ReadingList)}
          className="w-full cursor-pointer appearance-none rounded-lg border border-line bg-panel px-3 py-2 pr-8 text-sm outline-none hover:border-accent focus:border-accent"
        >
          {(Object.keys(LIST_NAMES) as ReadingList[]).map((l) => (
            <option key={l} value={l}>
              {LIST_NAMES[l]}
            </option>
          ))}
        </select>
        <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-xs text-muted">▾</span>
      </div>

      <dl className="mt-4 space-y-2 rounded-xl border border-line bg-panel p-4 text-sm">
        <Row label="Status" value={entry.status ? STATUS_NAMES[entry.status] : "—"} />
        <Row label="Tipo" value={entry.kind ?? "—"} />
        <Row label="Capítulos" value={String(entry.chapter_count)} />
        <Row label="Último lançamento" value={latest ? formatReleaseShort(latest.released) || "—" : "—"} />
        <Row
          label="Fonte"
          value={
            <a href={entry.url} target="_blank" rel="noreferrer" className="hover:text-accent-2">
              {SOURCE_NAMES[entry.source]} ↗
            </a>
          }
        />
        <SwitchSource entry={entry} />
        <div className="border-t border-line pt-2">
          <ComickRating entry={entry} comick={comick} />
        </div>
      </dl>

      <div className="mt-3 flex gap-2 text-xs">
        <button
          onClick={() => refresh.mutate()}
          disabled={refresh.isPending}
          className="flex-1 rounded-lg border border-line px-3 py-1.5 hover:border-accent disabled:opacity-60"
        >
          {refresh.isPending ? "Atualizando…" : "Atualizar"}
        </button>
        <button
          onClick={() => {
            if (confirm(`Remover "${entry.title}" da biblioteca?`)) remove.mutate();
          }}
          className="rounded-lg border border-line px-3 py-1.5 hover:border-red-500 hover:text-red-400"
        >
          Remover
        </button>
      </div>
      {entry.checked_at && (
        <p className="mt-2 text-center text-[11px] text-muted">
          Verificado em {new Date(entry.checked_at).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" })}
        </p>
      )}
    </aside>
  );
}

/** "Trocar fonte": cola a URL da mesma obra em outra fonte (lista e progresso continuam). */
function SwitchSource({ entry }: { entry: LibraryEntry }) {
  const qc = useQueryClient();
  const [editing, setEditing] = useState(false);
  const [url, setUrl] = useState("");
  const others = (Object.keys(SOURCE_NAMES) as (keyof typeof SOURCE_NAMES)[])
    .filter((s) => s !== entry.source)
    .map((s) => SOURCE_NAMES[s])
    .join(" ou ");

  const sw = useMutation({
    mutationFn: () => api.switchSource(entry.id, url),
    onSuccess: (d) => {
      qc.setQueryData(["manga", entry.id], d);
      qc.removeQueries({ queryKey: ["pages", entry.id] });
      qc.invalidateQueries({ queryKey: ["library"] });
      setEditing(false);
      setUrl("");
      toast(`Fonte trocada para ${SOURCE_NAMES[d.entry.source]} (${d.chapters.length} capítulos)`, "success");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  if (!editing) {
    return (
      <button onClick={() => setEditing(true)} className="-mt-1 block w-full text-right text-xs text-muted hover:text-accent-2">
        Trocar fonte
      </button>
    );
  }
  return (
    <form
      className="flex flex-col gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (url.trim() && !sw.isPending) sw.mutate();
      }}
    >
      <input
        autoFocus
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && setEditing(false)}
        placeholder={`URL da obra no ${others}`}
        className="w-full rounded-md border border-line bg-bg px-2 py-1.5 text-xs outline-none focus:border-accent"
      />
      <div className="flex gap-1.5 text-xs">
        <button
          type="submit"
          disabled={sw.isPending || !url.trim()}
          className="flex-1 rounded-md bg-accent px-2 py-1 font-medium text-white disabled:opacity-50"
        >
          {sw.isPending ? "Buscando…" : "Trocar"}
        </button>
        <button type="button" onClick={() => setEditing(false)} className="rounded-md border border-line px-2 py-1">
          Cancelar
        </button>
      </div>
    </form>
  );
}

/** Nota e votos do comick + "Corrigir vínculo" (colar a URL certa). */
function ComickRating({
  entry,
  comick,
}: {
  entry: LibraryEntry;
  comick: { data?: ComickMeta | null; isLoading: boolean; error: unknown };
}) {
  const qc = useQueryClient();
  const [editing, setEditing] = useState(false);
  const [url, setUrl] = useState("");

  const link = useMutation({
    mutationFn: () => api.linkComick(entry.id, url),
    onSuccess: (meta) => {
      qc.setQueryData(["comick", entry.id], meta);
      setEditing(false);
      setUrl("");
      toast(`Vinculado a "${meta.title ?? "comick"}"`, "success");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  const m = comick.data;
  let status: string | null = null;
  if (comick.isLoading) status = "buscando…";
  else if (comick.error) status = "indisponível agora";
  else if (!m) status = "não encontrado";

  return (
    <div className="space-y-2">
      {status || !m ? (
        <Row label="Comick" value={<span className="text-muted">{status}</span>} />
      ) : (
        <>
          <Row
            label="Nota"
            value={
              <a href={m.url ?? undefined} target="_blank" rel="noreferrer" className="hover:text-accent-2" title={`${m.title ?? ""} no comick`}>
                <span className="text-amber-400">★</span>{" "}
                {m.rating != null ? m.rating.toLocaleString("pt-BR", { maximumFractionDigits: 2 }) : "—"}
              </a>
            }
          />
          <Row label="Nº de avaliações" value={m.rating_count != null ? m.rating_count.toLocaleString("pt-BR") : "—"} />
        </>
      )}
      {!editing ? (
        <button onClick={() => setEditing(true)} className="mt-1.5 text-xs text-muted hover:text-accent-2">
          Corrigir vínculo
        </button>
      ) : (
        <form
          className="mt-2 flex flex-col gap-1.5"
          onSubmit={(e) => {
            e.preventDefault();
            if (url.trim() && !link.isPending) link.mutate();
          }}
        >
          <input
            autoFocus
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setEditing(false)}
            placeholder="https://comick.dev/comic/…"
            className="w-full rounded-md border border-line bg-bg px-2 py-1.5 text-xs outline-none focus:border-accent"
          />
          <div className="flex gap-1.5 text-xs">
            <button
              type="submit"
              disabled={link.isPending || !url.trim()}
              className="flex-1 rounded-md bg-accent px-2 py-1 font-medium text-white disabled:opacity-50"
            >
              {link.isPending ? "Buscando…" : "Salvar"}
            </button>
            <button type="button" onClick={() => setEditing(false)} className="rounded-md border border-line px-2 py-1">
              Cancelar
            </button>
          </div>
        </form>
      )}
    </div>
  );
}

function Row({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="shrink-0 text-muted">{label}</dt>
      <dd className="text-right">{value}</dd>
    </div>
  );
}

/** Só número e data: o título do capítulo costuma repetir o número. */
function ChapterList({ entry, chapters, read: readList }: { entry: LibraryEntry; chapters: ChapterInfo[]; read: number[] }) {
  const readSet = new Set(readList);
  // Ordem não é salva: sempre começa pelo mais novo.
  const [newestFirst, setNewestFirst] = useState(true);
  const sorted = newestFirst ? chapters : [...chapters].reverse();
  const qc = useQueryClient();
  const toggle = useMutation({
    mutationFn: ({ n, read }: { n: number; read: boolean }) => api.setChapterRead(entry.id, n, read),
    onSuccess: (d) => {
      qc.setQueryData(["manga", entry.id], d);
      qc.invalidateQueries({ queryKey: ["library"] });
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  return (
    <section className="mx-auto w-full max-w-3xl">
      <div className="mb-3 flex items-end justify-between">
        <h2 className="text-lg font-semibold">
          Capítulos <span className="text-sm font-normal text-muted">({chapters.length})</span>
        </h2>
        <button
          onClick={() => setNewestFirst((v) => !v)}
          className="rounded-lg border border-line bg-panel px-3 py-1.5 text-xs hover:border-accent"
        >
          {newestFirst ? "Ordem decrescente ↓" : "Ordem crescente ↑"}
        </button>
      </div>

      {chapters.length === 0 ? (
        <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
          Nenhum capítulo encontrado na fonte.
        </p>
      ) : (
        <ul className="divide-y divide-line overflow-hidden rounded-xl border border-line bg-panel">
          {sorted.map((c) => {
            const read = readSet.has(c.number);
            const current = entry.current_chapter === c.number;
            const row = (
              <>
                <span className={`flex items-center gap-2 font-medium ${read ? "text-muted/70" : ""}`}>
                  <span
                    className={`w-4 text-center text-xs ${read ? "text-emerald-400" : "text-transparent"}`}
                    title={read ? "Lido" : undefined}
                  >
                    ✓
                  </span>
                  Capítulo {formatChapter(c.number)}
                  {current && <span className="rounded bg-accent/15 px-1.5 py-0.5 text-[10px] font-normal text-accent-2">atual</span>}
                  {c.locked && <span className="text-xs font-normal">🔒 pago</span>}
                </span>
                <span className="shrink-0 text-xs text-muted">{formatRelease(c.released)}</span>
              </>
            );
            const cls = "flex min-w-0 flex-1 items-center justify-between gap-4 py-3 pl-4 text-sm";
            return (
              <li key={c.number} className={`flex items-center pr-2 ${c.locked ? "" : "hover:bg-panel-2"}`}>
                {c.locked ? (
                  <div className={`${cls} opacity-50`}>{row}</div>
                ) : (
                  <Link to={readerPath(entry.id, c.number)} className={cls}>
                    {row}
                  </Link>
                )}
                {c.locked ? (
                  <span className="w-9 shrink-0" />
                ) : (
                  <ReadToggle read={read} disabled={toggle.isPending} onClick={() => toggle.mutate({ n: c.number, read: !read })} />
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

/** Olho = marcar como lido; olho riscado (já lido) = marcar como não lido. */
function ReadToggle({ read, disabled, onClick }: { read: boolean; disabled: boolean; onClick: () => void }) {
  const label = read ? "Marcar como não lido" : "Marcar como lido";
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      title={label}
      aria-label={label}
      className={`ml-3 flex h-8 w-8 shrink-0 items-center justify-center rounded-md transition hover:bg-line disabled:opacity-50 ${read ? "text-muted" : "text-white/80 hover:text-white"}`}
    >
      <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z" />
        <circle cx="12" cy="12" r="3" />
        {read && <line x1="3" y1="3" x2="21" y2="21" />}
      </svg>
    </button>
  );
}
