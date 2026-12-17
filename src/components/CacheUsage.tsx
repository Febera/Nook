import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";

const mb = (b: number) => (b / (1024 * 1024)).toFixed(1);

/** "Cache: X MB / 100 MB" — atualiza sozinho a cada 10 s. */
export function CacheUsage() {
  const { data } = useQuery({ queryKey: ["cache"], queryFn: api.cacheStats, refetchInterval: 10_000 });
  if (!data) return null;
  const pct = Math.min(100, (data.bytes / data.limit) * 100);
  return (
    <div className="flex items-center gap-2 text-xs text-muted" title={`${data.files} imagens em cache`}>
      <span>
        Cache: {mb(data.bytes)} MB / {mb(data.limit)} MB
      </span>
      <div className="h-1.5 w-24 overflow-hidden rounded bg-panel-2">
        <div className="h-full bg-accent" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
