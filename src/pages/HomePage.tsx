import { useMutation, useQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { Link } from "react-router-dom";
import {
  api,
  byRecentClick,
  byRecentRead,
  errorMessage,
  formatChapter,
  nextChapterNumber,
  readerPath,
  releaseTime,
  type LibraryEntry,
} from "../lib/api";
import { CachedImage } from "../components/CachedImage";
import { MangaCard } from "../components/MangaCard";
import { toast } from "../lib/toast";
import { useUpdateStatus } from "../lib/updates";

/** Início: "Atualizações recentes" (Acompanhando com capítulo novo) e "Continuar lendo" (Lendo). */
export function HomePage() {
  const { data, isLoading, error } = useQuery({ queryKey: ["library"], queryFn: api.listLibrary });

  if (isLoading) return <p className="p-6 text-muted">Carregando…</p>;
  if (error || !data) return <p className="p-6 text-red-400">{errorMessage(error)}</p>;
  if (data.length === 0) return <EmptyLibrary />;

  const updates = data
    .filter((m) => m.list === "following" && m.unread_count > 0)
    .sort((a, b) => releaseTime(b.latest_release) - releaseTime(a.latest_release));

  const planned = data.filter((m) => m.list === "plan_to_read").sort(byRecentClick);
  const all = [...data].sort(byRecentRead);

  const reading = data
    .filter((m) => m.list === "reading")
    .sort((a, b) => (b.last_opened_at ?? "").localeCompare(a.last_opened_at ?? ""));

  return (
    <main className="mx-auto max-w-7xl space-y-10 px-6 py-6">
      <section>
        <div className="mb-4 flex items-end justify-between gap-4">
          <SectionTitle title="Atualizações recentes" count={updates.length} />
          <CheckNow />
        </div>
        {updates.length === 0 ? (
          <Hint>Nenhum capítulo novo nos mangás que você acompanha.</Hint>
        ) : (
          <Carousel items={updates} render={(m) => <UpdateCard key={m.id} entry={m} />} />
        )}
      </section>

      <section>
        <div className="mb-4">
          <SectionTitle title="Continuar lendo" count={reading.length} />
        </div>
        {reading.length === 0 ? (
          <Hint>
            Nada em "Lendo". Abra um capítulo de qualquer mangá e ele aparece aqui. A biblioteca completa está em{" "}
            <Link to="/listas" className="text-accent-2 hover:underline">
              Listas
            </Link>
            .
          </Hint>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-x-5 gap-y-7">
            {reading.map((m) => (
              <ContinueCard key={m.id} entry={m} />
            ))}
          </div>
        )}
      </section>

      <section>
        <div className="mb-4">
          <Link to={PLANNED_LINK} className="hover:text-accent-2" title='Ver "Pretendo ler" em Listas'>
            <SectionTitle title="Uma nova leitura ›" count={planned.length} />
          </Link>
        </div>
        {planned.length === 0 ? (
          <Hint>Nada em "Pretendo ler". Adicione um mangá pela busca (Ctrl+K).</Hint>
        ) : (
          <Carousel items={planned} render={(m) => <PlannedCard key={m.id} entry={m} />} />
        )}
      </section>

      <section>
        <div className="mb-4 flex items-end justify-between">
          <Link to={ALL_TITLES_LINK} className="group/title hover:text-accent-2" title="Ver todos em Listas">
            <SectionTitle title="Todos os títulos ›" count={all.length} />
          </Link>
        </div>
        {/* 3 linhas de 7 na tela inicial; o resto fica em Listas. */}
        <div className="grid grid-cols-7 gap-x-5 gap-y-7">
          {all.slice(0, HOME_ALL_LIMIT).map((m) => (
            <MangaCard key={m.id} entry={m} />
          ))}
        </div>
        {all.length > HOME_ALL_LIMIT && (
          <div className="mt-3 flex justify-end">
            <Link to={ALL_TITLES_LINK} className="text-xs text-muted hover:text-accent-2">
              Ver mais ({all.length - HOME_ALL_LIMIT}) ›
            </Link>
          </div>
        )}
      </section>
    </main>
  );
}

const HOME_ALL_LIMIT = 21;
const ALL_TITLES_LINK = "/listas?lista=all&ordem=read&dir=desc";
/** Mesma ordem do carrossel: clicado por último, depois lançamento mais novo. */
const PLANNED_LINK = "/listas?lista=plan_to_read&ordem=click&dir=desc";

/** "Verificar agora" + quando foi a última verificação (automática a cada 30 min). */
function CheckNow() {
  const status = useUpdateStatus();
  const check = useMutation({
    mutationFn: api.checkUpdatesNow,
    onSuccess: (s) => {
      const r = s.last;
      if (!r) return;
      const novos = r.new.length;
      toast(
        novos ? `${novos} ${novos === 1 ? "mangá com capítulo novo" : "mangás com capítulos novos"}` : "Nenhum capítulo novo",
        novos ? "success" : "info",
      );
      const f = r.failed.length;
      if (f) toast(f === 1 ? "1 mangá não pôde ser verificado (fonte fora do ar?)" : `${f} mangás não puderam ser verificados (fonte fora do ar?)`, "error");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });
  const running = check.isPending || status.data?.running;
  const last = status.data?.last?.finished_at;
  return (
    <div className="flex items-center gap-3 text-xs text-muted">
      {last && (
        <span title={`Verifica sozinho a cada ${status.data?.interval_minutes ?? 30} min`}>
          Verificado às {new Date(last).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}
        </span>
      )}
      <button
        onClick={() => check.mutate()}
        disabled={running}
        className="rounded-lg border border-line bg-panel px-3 py-1.5 text-sm text-white hover:border-accent disabled:opacity-60"
      >
        {running ? "Verificando…" : "Verificar agora"}
      </button>
    </div>
  );
}

function SectionTitle({ title, count }: { title: string; count: number }) {
  return (
    <h2 className="text-xl font-semibold">
      {title} {count > 0 && <span className="text-sm font-normal text-muted">({count})</span>}
    </h2>
  );
}

function Hint({ children }: { children: React.ReactNode }) {
  return <p className="rounded-xl border border-dashed border-line px-5 py-6 text-sm text-muted">{children}</p>;
}

/**
 * Faixa horizontal: arrastar com o mouse, roda do mouse ou setas.
 * Arrastar não abre o card (o clique só vale se o mouse quase não se mexeu).
 */
function Carousel({ items, render }: { items: LibraryEntry[]; render: (m: LibraryEntry) => React.ReactNode }) {
  const track = useRef<HTMLDivElement>(null);
  const drag = useRef({ active: false, startX: 0, startScroll: 0, moved: false });
  const [dragging, setDragging] = useState(false);
  const scroll = (dir: number) => track.current?.scrollBy({ left: dir * track.current.clientWidth * 0.8, behavior: "smooth" });

  function onPointerDown(e: React.PointerEvent) {
    if (e.button !== 0 || !track.current) return;
    drag.current = { active: true, startX: e.clientX, startScroll: track.current.scrollLeft, moved: false };
  }
  function onPointerMove(e: React.PointerEvent) {
    const d = drag.current;
    if (!d.active || !track.current) return;
    const dx = e.clientX - d.startX;
    if (!d.moved && Math.abs(dx) > 5) {
      d.moved = true;
      setDragging(true);
      track.current.setPointerCapture(e.pointerId);
    }
    if (d.moved) track.current.scrollLeft = d.startScroll - dx;
  }
  function endDrag(e: React.PointerEvent) {
    drag.current.active = false;
    if (track.current?.hasPointerCapture(e.pointerId)) track.current.releasePointerCapture(e.pointerId);
    setDragging(false);
  }

  return (
    <div className="group/carousel relative">
      <div
        ref={track}
        onWheel={(e) => {
          if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) track.current?.scrollBy({ left: e.deltaY });
        }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onDragStart={(e) => e.preventDefault()}
        onClickCapture={(e) => {
          // Fim de um arraste: engole o clique para não abrir o card.
          if (drag.current.moved) {
            e.preventDefault();
            e.stopPropagation();
            drag.current.moved = false;
          }
        }}
        className={`no-scrollbar flex gap-5 overflow-x-auto pb-2 select-none ${dragging ? "cursor-grabbing" : "cursor-grab snap-x scroll-smooth"}`}
      >
        {items.map(render)}
      </div>
      {items.length > 5 && (
        <>
          <Arrow side="left" onClick={() => scroll(-1)} />
          <Arrow side="right" onClick={() => scroll(1)} />
        </>
      )}
    </div>
  );
}

function Arrow({ side, onClick }: { side: "left" | "right"; onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      className={`absolute top-1/3 ${side === "left" ? "-left-4" : "-right-4"} flex h-10 w-10 items-center justify-center rounded-full bg-panel/95 text-lg opacity-0 shadow-xl ring-1 ring-line transition group-hover/carousel:opacity-100 hover:ring-accent`}
    >
      {side === "left" ? "‹" : "›"}
    </button>
  );
}

/** Card do carrossel: clicar abre o primeiro capítulo não lido; o título leva à página da obra. */
function UpdateCard({ entry }: { entry: LibraryEntry }) {
  const next = nextChapterNumber(entry);
  return (
    <div className="w-40 shrink-0 snap-start">
      <Link to={next != null ? readerPath(entry.id, next) : `/manga/${entry.id}`} className="group/card relative block">
        <CachedImage
          url={entry.cover_url}
          alt={entry.title}
          className="aspect-[2/3] rounded-lg ring-1 ring-line transition group-hover/card:ring-accent"
        />
        <span className="absolute top-2 right-2 rounded-md bg-accent px-2 py-0.5 text-xs font-semibold text-white shadow">
          +{entry.unread_count} {entry.unread_count === 1 ? "novo" : "novos"}
        </span>
        <span className="absolute inset-x-2 bottom-2 rounded-md bg-black/75 py-1 text-center text-xs opacity-0 transition group-hover/card:opacity-100">
          Ler cap. {formatChapter(next)}
        </span>
      </Link>
      <Link to={`/manga/${entry.id}`} className="mt-2 line-clamp-2 text-sm font-medium leading-snug hover:text-accent-2">
        {entry.title}
      </Link>
      <div className="mt-0.5 text-xs text-muted">Até o cap. {formatChapter(entry.latest_chapter)}</div>
    </div>
  );
}

/** Card do "Uma nova leitura": abre a página da obra. */
function PlannedCard({ entry }: { entry: LibraryEntry }) {
  return (
    <div className="w-40 shrink-0 snap-start">
      <MangaCard entry={entry} detail={entry.chapter_count === 1 ? "1 capítulo" : `${entry.chapter_count} capítulos`} />
    </div>
  );
}

/** Card do "Continuar lendo": clicar abre o capítulo de onde parou. */
function ContinueCard({ entry }: { entry: LibraryEntry }) {
  const next = nextChapterNumber(entry);
  const read = entry.last_read ?? 0;
  const pct = entry.latest_chapter ? Math.min(100, (read / entry.latest_chapter) * 100) : 0;
  return (
    <div>
      <Link to={next != null ? readerPath(entry.id, next) : `/manga/${entry.id}`} className="group block">
        <CachedImage
          url={entry.cover_url}
          alt={entry.title}
          className="aspect-[2/3] rounded-lg ring-1 ring-line transition group-hover:ring-accent"
        />
        <div className="mt-1.5 h-1 overflow-hidden rounded bg-panel-2" title={`Lido até o cap. ${formatChapter(entry.last_read)}`}>
          <div className="h-full bg-accent" style={{ width: `${pct}%` }} />
        </div>
      </Link>
      <Link to={`/manga/${entry.id}`} className="mt-2 line-clamp-2 block text-sm font-medium leading-snug hover:text-accent-2">
        {entry.title}
      </Link>
      <div className="mt-0.5 text-xs text-muted">
        Cap. {formatChapter(next)} de {formatChapter(entry.latest_chapter)}
      </div>
    </div>
  );
}

function EmptyLibrary() {
  return (
    <div className="mx-auto mt-24 max-w-md rounded-xl border border-dashed border-line p-8 text-center">
      <p className="text-lg font-medium">Sua biblioteca está vazia</p>
      <p className="mt-2 text-sm text-muted">
        Clique na busca (ou Ctrl+K), cole a URL de um mangá do <b>demonicscans.org</b>, <b>webtoons.com</b> ou <b>roliascan.com</b>{" "}
        (página da obra ou de um capítulo) e tecle <b>Enter</b>.
      </p>
    </div>
  );
}
