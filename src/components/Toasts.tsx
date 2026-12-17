import { useToasts } from "../lib/toast";

const COLORS = {
  info: "border-line bg-panel",
  success: "border-emerald-500/50 bg-emerald-950/80",
  error: "border-red-500/50 bg-red-950/80",
};

/** Avisos pequenos, centralizados embaixo. */
export function Toasts() {
  const { toasts, dismiss } = useToasts();
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-5 z-50 flex flex-col items-center gap-2">
      {toasts.map((t) => (
        <button
          key={t.id}
          onClick={() => dismiss(t.id)}
          className={`pointer-events-auto max-w-lg rounded-lg border px-4 py-2 text-sm shadow-lg backdrop-blur ${COLORS[t.kind]}`}
        >
          {t.text}
        </button>
      ))}
    </div>
  );
}
