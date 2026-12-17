import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useSearchParams } from "react-router-dom";
import { api, byRecentClick, byRecentRead, errorMessage, LIST_NAMES, releaseTime, type LibraryEntry, type ReadingList } from "../lib/api";
import { MangaCard } from "../components/MangaCard";
import { CacheUsage } from "../components/CacheUsage";

type Tab = ReadingList | "all";
type SortKey = "read" | "click" | "release" | "rating" | "chapters" | "title";

const SORTS: Record<SortKey, { label: string; value: (m: LibraryEntry) => number | string }> = {
  read: { label: "Lido recentemente", value: (m) => (m.last_read_at ? Date.parse(m.last_read_at) : -1) },
  click: { label: "Clicado recentemente", value: (m) => (m.last_viewed_at ? Date.parse(m.last_viewed_at) : -1) },
  release: { label: "Último lançamento", value: (m) => releaseTime(m.latest_release) },
  rating: { label: "Nota do comick", value: (m) => m.comick_rating ?? -1 },
  chapters: { label: "Nº de capítulos", value: (m) => m.chapter_count },
  title: { label: "Título", value: (m) => m.title.toLowerCase() },
};

const TABS: Tab[] = ["all", "plan_to_read", "reading", "following", "completed", "dropped"];

/** Biblioteca por lista, com ordenação. Aba, critério e ordem ficam na URL (voltar mantém a escolha). */
export function ListsPage() {
  const { data, isLoading, error } = useQuery({ queryKey: ["library"], queryFn: api.listLibrary });
  const [params, setParams] = useSearchParams();
  const tab = (params.get("lista") as Tab) ?? "all";
  const sort = (params.get("ordem") as SortKey) ?? "release";
  const asc = params.get("dir") === "asc";

  const set = (key: string, value: string) =>
    setParams(
      (p) => {
        p.set(key, value);
        return p;
      },
      { replace: true },
    );

  const counts = useMemo(() => {
    const c: Record<Tab, number> = { all: 0, plan_to_read: 0, reading: 0, following: 0, completed: 0, dropped: 0 };
    for (const m of data ?? []) {
      c.all++;
      c[m.list]++;
    }
    return c;
  }, [data]);

  const shown = useMemo(() => {
    const get = SORTS[sort]?.value ?? SORTS.release.value;
    const list = (data ?? []).filter((m) => tab === "all" || m.list === tab);
    // "Lido recentemente" usa a mesma regra do Início (nunca lidos: clique e lançamento).
    if (sort === "read") return list.sort((a, b) => (asc ? -byRecentRead(a, b) : byRecentRead(a, b)));
    // "Clicado recentemente" = ordem do carrossel "Uma nova leitura".
    if (sort === "click") return list.sort((a, b) => (asc ? -byRecentClick(a, b) : byRecentClick(a, b)));
    return list.sort((a, b) => {
      const va = get(a);
      const vb = get(b);
      const cmp = typeof va === "string" ? va.localeCompare(vb as string, "pt-BR") : va - (vb as number);
      return asc ? cmp : -cmp;
    });
  }, [data, tab, sort, asc]);

  return (
    <main className="mx-auto max-w-7xl px-6 py-6">
      <div className="mb-5 flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-wrap gap-1 rounded-xl bg-panel p-1">
          {TABS.map((t) => (
            <button
              key={t}
              onClick={() => set("lista", t)}
              className={`rounded-lg px-3 py-1.5 text-sm ${tab === t ? "bg-accent font-medium text-white" : "text-muted hover:text-white"}`}
            >
              {t === "all" ? "Todas" : LIST_NAMES[t]} <span className="text-xs opacity-70">{counts[t]}</span>
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2 text-sm">
          <span className="text-muted">Ordenar por</span>
          <div className="relative">
            <select
              value={sort}
              onChange={(e) => set("ordem", e.target.value)}
              className="cursor-pointer appearance-none rounded-lg border border-line bg-panel py-1.5 pr-8 pl-3 outline-none hover:border-accent"
            >
              {(Object.keys(SORTS) as SortKey[]).map((k) => (
                <option key={k} value={k}>
                  {SORTS[k].label}
                </option>
              ))}
            </select>
            <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-xs text-muted">▾</span>
          </div>
          <button
            onClick={() => set("dir", asc ? "desc" : "asc")}
            className="rounded-lg border border-line bg-panel px-3 py-1.5 hover:border-accent"
          >
            {asc ? "Ordem crescente ↑" : "Ordem decrescente ↓"}
          </button>
        </div>
      </div>

      {isLoading && <p className="text-muted">Carregando…</p>}
      {error && <p className="text-red-400">{errorMessage(error)}</p>}
      {data && shown.length === 0 && (
        <p className="rounded-xl border border-dashed border-line px-5 py-6 text-sm text-muted">
          {data.length === 0 ? "Sua biblioteca está vazia. Use a busca (Ctrl+K) para adicionar um mangá." : "Nenhum mangá nesta lista."}
        </p>
      )}

      <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-x-5 gap-y-7">
        {shown.map((m) => (
          <MangaCard key={m.id} entry={m} detail={detailFor(m, sort)} />
        ))}
      </div>

      <div className="mt-10 flex justify-end">
        <CacheUsage />
      </div>
    </main>
  );
}

/** Linha de baixo do card mostra o dado usado na ordenação. */
function detailFor(m: LibraryEntry, sort: SortKey): string | undefined {
  if (sort === "rating") return m.comick_rating != null ? `★ ${m.comick_rating.toLocaleString("pt-BR", { maximumFractionDigits: 2 })}` : "sem nota";
  if (sort === "chapters") return `${m.chapter_count} capítulos`;
  if (sort === "click") {
    return m.last_viewed_at
      ? `Clicado ${new Date(m.last_viewed_at).toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit", year: "numeric" })}`
      : "Nunca aberto";
  }
  if (sort === "read") {
    return m.last_read_at
      ? `Lido ${new Date(m.last_read_at).toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit", year: "numeric" })}`
      : "Ainda não lido";
  }
  if (sort === "release" && m.latest_release) {
    const d = new Date(releaseTime(m.latest_release));
    return `Lançado ${d.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit", year: "numeric" })}`;
  }
  return undefined;
}
