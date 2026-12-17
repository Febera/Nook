import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, errorMessage, formatChapter, LIST_NAMES, looksLikeUrl, type LibraryEntry } from "../lib/api";
import { normalize } from "../lib/search";
import { toast } from "../lib/toast";
import { CachedImage } from "./CachedImage";

const MAX_RESULTS = 8;

/**
 * Busca em sobreposição: a página atual continua aberta por trás.
 * Texto → resultados da biblioteca; URL colada → opção "Adicionar".
 * Atalhos: Ctrl+K ou "/" abre, ↑/↓ escolhe, Enter abre, Esc fecha.
 */
export function SearchOverlay({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const navigate = useNavigate();
  const qc = useQueryClient();
  const { data: library = [] } = useQuery({ queryKey: ["library"], queryFn: api.listLibrary, enabled: open });

  const isUrl = looksLikeUrl(query);

  const results = useMemo(() => {
    const q = normalize(query.trim());
    if (!q || isUrl) return [];
    return library
      .filter((m) => [m.title, ...m.alt_titles].some((t) => normalize(t).includes(q)))
      .slice(0, MAX_RESULTS);
  }, [library, query, isUrl]);

  const add = useMutation({
    mutationFn: (url: string) => api.addManga(url),
    onSuccess: (detail) => {
      qc.invalidateQueries({ queryKey: ["library"] });
      qc.setQueryData(["manga", detail.entry.id], detail);
      toast(`"${detail.entry.title}" adicionado (${detail.chapters.length} capítulos)`, "success");
      close();
      navigate(`/manga/${detail.entry.id}`);
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });

  useEffect(() => {
    if (open) {
      setActive(0);
      requestAnimationFrame(() => inputRef.current?.select());
    }
  }, [open]);

  useEffect(() => setActive(0), [query]);

  function close() {
    setQuery("");
    onClose();
  }

  function openEntry(m: LibraryEntry) {
    close();
    navigate(`/manga/${m.id}`);
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.key === "Escape") return close();
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((i) => Math.min(i + 1, Math.max(results.length - 1, 0)));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (isUrl) {
        if (!add.isPending) add.mutate(query.trim());
      } else if (results[active]) {
        openEntry(results[active]);
      }
    }
  }

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex justify-center bg-black/60 px-4 pt-[12vh] backdrop-blur-sm" onMouseDown={close}>
      <div
        className="h-fit w-full max-w-2xl overflow-hidden rounded-xl border border-line bg-panel shadow-2xl"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-3 border-b border-line px-4">
          <span className="text-muted">⌕</span>
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder="Buscar na biblioteca ou colar a URL de um mangá…"
            className="w-full bg-transparent py-3.5 text-sm outline-none placeholder:text-muted"
          />
          <kbd className="rounded border border-line px-1.5 py-0.5 text-[10px] text-muted">Esc</kbd>
        </div>

        {isUrl && (
          <button
            onClick={() => add.mutate(query.trim())}
            disabled={add.isPending}
            className="flex w-full items-center justify-between bg-panel-2 px-4 py-3 text-left text-sm hover:bg-line disabled:opacity-60"
          >
            <span className="truncate">
              {add.isPending ? "Buscando a obra na fonte…" : "Adicionar à biblioteca"}
              <span className="ml-2 text-muted">{query.trim()}</span>
            </span>
            <kbd className="ml-3 shrink-0 rounded border border-line px-1.5 py-0.5 text-[10px] text-muted">Enter</kbd>
          </button>
        )}

        {results.length > 0 && (
          <ul className="max-h-[60vh] overflow-y-auto py-1">
            {results.map((m, i) => (
              <li key={m.id}>
                <button
                  onMouseEnter={() => setActive(i)}
                  onClick={() => openEntry(m)}
                  className={`flex w-full items-center gap-3 px-4 py-2 text-left ${i === active ? "bg-panel-2" : ""}`}
                >
                  <CachedImage url={m.cover_url} alt="" className="h-14 w-10 shrink-0 rounded" />
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium">{m.title}</div>
                    <div className="text-xs text-muted">
                      Cap. {formatChapter(m.latest_chapter)} · {LIST_NAMES[m.list]}
                    </div>
                  </div>
                </button>
              </li>
            ))}
          </ul>
        )}

        {!isUrl && query.trim() && results.length === 0 && (
          <p className="px-4 py-4 text-sm text-muted">Nada na biblioteca com “{query.trim()}”.</p>
        )}
        {!query.trim() && (
          <p className="px-4 py-4 text-xs text-muted">
            Digite parte do título (inclui títulos alternativos) ou cole a URL de uma obra ou capítulo do demonicscans,
            webtoons ou roliascan.
          </p>
        )}
      </div>
    </div>
  );
}
