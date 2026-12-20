import { useEffect, useRef, useState } from "react";
import type { ReaderPrefs, ResolvedPrefs } from "../../lib/api";
import { Toggle } from "../Toggle";

interface Props {
  resolved: ResolvedPrefs;
  onChange: (prefs: ReaderPrefs) => void;
  onReset: () => void;
}

const ZOOM_STEP = 10;

/** Botão flutuante (canto inferior direito) com os ajustes deste mangá. */
export function ReaderFab({ resolved, onChange, onReset }: Props) {
  const [open, setOpen] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const p = resolved.prefs;
  const set = (patch: Partial<ReaderPrefs>) => onChange({ ...p, ...patch });

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !panel.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc);
    };
  }, [open]);

  return (
    <div ref={panel} data-no-toggle className="fixed right-6 bottom-6 z-40 flex flex-col items-end gap-3">
      {open && (
        <div className="w-72 rounded-xl border border-line bg-panel/95 p-4 text-sm shadow-2xl backdrop-blur">
          <div className="mb-3 flex items-center justify-between">
            <span className="font-semibold">Ajustes do leitor</span>
            <span className="text-[11px] text-muted">{resolved.custom ? "deste mangá" : "padrão"}</span>
          </div>

          <Label>Modo</Label>
          <div className="mb-4 grid grid-cols-2 gap-1 rounded-lg bg-bg p-1">
            {(["chapter", "infinite"] as const).map((m) => (
              <button
                key={m}
                onClick={() => set({ mode: m })}
                className={`rounded-md py-1.5 text-xs ${p.mode === m ? "bg-accent font-medium text-white" : "text-muted hover:text-white"}`}
              >
                {m === "chapter" ? "Capítulo" : "Rolagem infinita"}
              </button>
            ))}
          </div>

          <Label>Zoom</Label>
          <div className={`mb-4 flex items-center gap-2 ${p.fit_width ? "opacity-40" : ""}`}>
            <RoundBtn disabled={p.fit_width || p.zoom <= 20} onClick={() => set({ zoom: p.zoom - ZOOM_STEP })}>
              −
            </RoundBtn>
            <input
              type="range"
              min={20}
              max={100}
              step={ZOOM_STEP}
              value={p.zoom}
              disabled={p.fit_width}
              onChange={(e) => set({ zoom: Number(e.target.value) })}
              className="flex-1 accent-[var(--color-accent)]"
            />
            <RoundBtn disabled={p.fit_width || p.zoom >= 100} onClick={() => set({ zoom: p.zoom + ZOOM_STEP })}>
              +
            </RoundBtn>
            <span className="w-10 text-right text-xs tabular-nums">{p.zoom}%</span>
          </div>

          <Toggle label="Ajustar à largura" checked={p.fit_width} onChange={(v) => set({ fit_width: v })} />
          <Toggle
            label="Manter proporção"
            hint="Desligado: cada página ocupa a altura da tela"
            checked={p.keep_aspect}
            onChange={(v) => set({ keep_aspect: v })}
          />
          <Toggle
            label="Ignorar capítulos decimais"
            hint="Ex.: 2.5 ou 2.1 — vai do 2 direto para o 3"
            checked={p.skip_decimals}
            onChange={(v) => set({ skip_decimals: v })}
          />

          <button
            onClick={onReset}
            disabled={!resolved.custom}
            className="mt-3 w-full rounded-lg border border-line py-1.5 text-xs hover:border-accent disabled:opacity-40"
          >
            Restaurar padrão
          </button>
        </div>
      )}
      <button
        onClick={() => setOpen((v) => !v)}
        title="Ajustes do leitor"
        className={`flex h-12 w-12 items-center justify-center rounded-full text-xl shadow-xl transition ${open ? "bg-accent text-white" : "bg-panel/90 text-muted ring-1 ring-line hover:text-white"}`}
      >
        ⚙
      </button>
    </div>
  );
}

function Label({ children }: { children: React.ReactNode }) {
  return <div className="mb-1.5 text-xs text-muted">{children}</div>;
}

function RoundBtn(props: React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      {...props}
      className="flex h-7 w-7 items-center justify-center rounded-full border border-line text-sm hover:border-accent disabled:opacity-40"
    />
  );
}
