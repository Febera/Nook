import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, errorMessage, type AppSettings, type ReaderPrefs } from "../lib/api";
import { useSaveSettings, useSettings } from "../lib/settings";
import { toast } from "../lib/toast";
import { Toggle } from "../components/Toggle";

const CACHE_OPTIONS = [50, 100, 250, 500, 1000, 2000, 5000];
const INTERVAL_OPTIONS = [15, 30, 60, 120, 240, 720];
const TTL_OPTIONS = [0, 6, 12, 24, 48, 72, 168];

/** Configurações globais. Cada mudança é salva e aplicada na hora. */
export function SettingsPage() {
  const { data, error } = useSettings();
  const save = useSaveSettings();

  if (error) return <p className="p-6 text-red-400">{errorMessage(error)}</p>;
  if (!data) return <p className="p-6 text-muted">Carregando…</p>;

  const set = (patch: Partial<AppSettings>) => save.mutate({ ...data, ...patch });
  const setReader = (patch: Partial<ReaderPrefs>) => set({ reader: { ...data.reader, ...patch } });

  return (
    <main className="mx-auto max-w-3xl space-y-6 px-6 py-6">
      <h1 className="text-xl font-semibold">Configurações</h1>

      <Section title="Leitor — padrão" hint="Vale para os mangás sem ajustes próprios (botão ⚙ no leitor).">
        <Row label="Modo">
          <Segmented
            value={data.reader.mode}
            options={[
              ["chapter", "Capítulo"],
              ["infinite", "Rolagem infinita"],
            ]}
            onChange={(mode) => setReader({ mode })}
          />
        </Row>
        <Row label="Zoom" hint="Largura das páginas em % da janela">
          <div className={`flex items-center gap-3 ${data.reader.fit_width ? "opacity-40" : ""}`}>
            <input
              type="range"
              min={20}
              max={100}
              step={10}
              value={data.reader.zoom}
              disabled={data.reader.fit_width}
              onChange={(e) => setReader({ zoom: Number(e.target.value) })}
              className="w-48 accent-[var(--color-accent)]"
            />
            <span className="w-10 text-right text-xs tabular-nums">{data.reader.zoom}%</span>
          </div>
        </Row>
        <Toggle label="Ajustar à largura" checked={data.reader.fit_width} onChange={(v) => setReader({ fit_width: v })} />
        <Toggle
          label="Manter proporção"
          hint="Desligado: cada página ocupa a altura da tela"
          checked={data.reader.keep_aspect}
          onChange={(v) => setReader({ keep_aspect: v })}
        />
        <Toggle
          label="Ignorar capítulos decimais"
          hint="Ex.: 2.5 ou 2.1 — vai do 2 direto para o 3"
          checked={data.reader.skip_decimals}
          onChange={(v) => setReader({ skip_decimals: v })}
        />
      </Section>

      <Section title="Navegação">
        <Toggle
          label="Atalhos de teclado"
          hint="← → trocam de capítulo no leitor (F11 e Ctrl+K funcionam sempre)"
          checked={data.shortcuts}
          onChange={(v) => set({ shortcuts: v })}
        />
        <Row label="Pré-carregar o próximo capítulo" hint="Páginas baixadas antes, perto do fim do capítulo (0 = desligado)">
          <div className="flex items-center gap-3">
            <input
              type="range"
              min={0}
              max={10}
              value={data.preload_images}
              onChange={(e) => set({ preload_images: Number(e.target.value) })}
              className="w-40 accent-[var(--color-accent)]"
            />
            <span className="w-16 text-right text-xs tabular-nums">
              {data.preload_images === 0 ? "desligado" : `${data.preload_images} pág.`}
            </span>
          </div>
        </Row>
      </Section>

      <Section title="Inicialização">
        <Toggle
          label="Iniciar com o Windows"
          hint="O app abre quando você entra no Windows e segue procurando capítulos novos"
          checked={data.start_with_windows}
          onChange={(v) => set({ start_with_windows: v, start_minimized: v ? data.start_minimized : false })}
        />
        {data.start_with_windows && (
          <Toggle
            label="Iniciar minimizado na bandeja"
            hint="Quando aberto pelo Windows, mostra só o ícone da bandeja. Abrir o app você mesmo sempre mostra a janela."
            checked={data.start_minimized}
            onChange={(v) => set({ start_minimized: v })}
          />
        )}
      </Section>

      <Section title="Atualizações">
        <Row label="Procurar capítulos novos a cada">
          <Select
            value={data.check_interval_minutes}
            options={INTERVAL_OPTIONS.map((m) => [m, m < 60 ? `${m} min` : `${m / 60} h`])}
            onChange={(m) => set({ check_interval_minutes: m })}
          />
        </Row>
        <Toggle
          label="Notificações do Windows"
          hint='Quando sai capítulo de algo em "Acompanhando"'
          checked={data.notifications}
          onChange={(v) => set({ notifications: v })}
        />
      </Section>

      <Section
        title="Cache de imagens"
        hint="Capas e páginas ficam no disco. O capítulo inteiro é baixado ao abrir; os que ficam 2 ou mais capítulos para trás saem sozinhos, e as menos usadas saem quando passa do limite."
      >
        <Row label="Tamanho máximo">
          <Select
            value={data.cache_limit_mb}
            options={CACHE_OPTIONS.map((mb) => [mb, mb >= 1000 ? `${mb / 1000} GB` : `${mb} MB`])}
            onChange={(mb) => set({ cache_limit_mb: mb })}
          />
        </Row>
        <Row
          label="Apagar páginas de mangás parados"
          hint="Mangá sem ser lido por esse tempo perde as páginas do cache (capas ficam)"
        >
          <Select
            value={data.cache_ttl_hours}
            options={TTL_OPTIONS.map((h) => [h, h === 0 ? "nunca" : h < 48 ? `${h} h` : `${h / 24} dias`])}
            onChange={(h) => set({ cache_ttl_hours: h })}
          />
        </Row>
        <Toggle
          label="Avisar quando o cache não comporta o capítulo"
          hint="Aviso no rodapé: o capítulo é lido normalmente, mas pode carregar durante a leitura"
          checked={data.cache_warnings}
          onChange={(v) => set({ cache_warnings: v })}
        />
        <CacheRow />
      </Section>
    </main>
  );
}

function CacheRow() {
  const qc = useQueryClient();
  const { data } = useQuery({ queryKey: ["cache"], queryFn: api.cacheStats, refetchInterval: 5000 });
  const clear = useMutation({
    mutationFn: api.clearCache,
    onSuccess: (s) => {
      qc.setQueryData(["cache"], s);
      toast("Cache limpo");
    },
    onError: (e) => toast(errorMessage(e), "error"),
  });
  if (!data) return null;
  const mb = (b: number) => (b / (1024 * 1024)).toFixed(1);
  const pct = Math.min(100, (data.bytes / data.limit) * 100);
  return (
    <Row label="Em uso" hint={`${data.files} imagens`}>
      <div className="flex items-center gap-3">
        <div className="h-1.5 w-32 overflow-hidden rounded bg-panel-2">
          <div className="h-full bg-accent" style={{ width: `${pct}%` }} />
        </div>
        <span className="text-xs tabular-nums">
          {mb(data.bytes)} / {mb(data.limit)} MB
        </span>
        <button
          onClick={() => clear.mutate()}
          disabled={clear.isPending || data.files === 0}
          className="rounded-md border border-line px-2.5 py-1 text-xs hover:border-red-500 hover:text-red-400 disabled:opacity-40"
        >
          Limpar
        </button>
      </div>
    </Row>
  );
}

function Section({ title, hint, children }: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <section className="rounded-xl border border-line bg-panel p-5 text-sm">
      <h2 className="font-semibold">{title}</h2>
      {hint && <p className="mt-0.5 text-xs text-muted">{hint}</p>}
      <div className="mt-3 space-y-2">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-1">
      <span>
        {label}
        {hint && <span className="block text-[11px] text-muted">{hint}</span>}
      </span>
      {children}
    </div>
  );
}

function Segmented<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
}) {
  return (
    <div className="flex gap-1 rounded-lg bg-bg p-1">
      {options.map(([v, label]) => (
        <button
          key={v}
          onClick={() => onChange(v)}
          className={`rounded-md px-3 py-1 text-xs ${value === v ? "bg-accent font-medium text-white" : "text-muted hover:text-white"}`}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

function Select({
  value,
  options,
  onChange,
}: {
  value: number;
  options: [number, string][];
  onChange: (v: number) => void;
}) {
  // Mostra também um valor salvo que não está na lista (ex.: editado à mão).
  const all = options.some(([v]) => v === value) ? options : [...options, [value, String(value)] as [number, string]];
  return (
    <div className="relative">
      <select
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="cursor-pointer appearance-none rounded-lg border border-line bg-bg py-1.5 pr-8 pl-3 outline-none hover:border-accent"
      >
        {all.map(([v, label]) => (
          <option key={v} value={v}>
            {label}
          </option>
        ))}
      </select>
      <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-xs text-muted">▾</span>
    </div>
  );
}
