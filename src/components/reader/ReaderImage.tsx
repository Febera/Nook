import { useState } from "react";
import type { ReaderPrefs } from "../../lib/api";
import { imageSrc } from "../../lib/img";

/**
 * Uma página. `loading="lazy"` faz o WebView só pedir a imagem quando ela se aproxima da tela;
 * até carregar, um bloco alto segura o espaço para as de baixo não serem pedidas antes da hora.
 */
export function ReaderImage({ url, index, prefs }: { url: string; index: number; prefs: ReaderPrefs }) {
  const [state, setState] = useState<"loading" | "ok" | "error">("loading");
  const [attempt, setAttempt] = useState(0);
  // A query muda a URL para o WebView pedir de novo; o Rust ignora a query (usa só o caminho).
  const src = imageSrc(url) + (attempt ? `?tentativa=${attempt}` : "");

  if (state === "error") {
    return (
      <div className="flex h-64 w-full flex-col items-center justify-center gap-2 bg-panel text-sm text-muted">
        <span>Não consegui carregar a página {index + 1}.</span>
        <button
          onClick={() => {
            setAttempt((a) => a + 1);
            setState("loading");
          }}
          className="rounded-md border border-line px-3 py-1 text-xs hover:border-accent"
        >
          Tentar de novo
        </button>
      </div>
    );
  }

  return (
    <div className={`relative w-full ${state === "loading" ? "min-h-[70vh] bg-panel/40" : ""}`}>
      {state === "loading" && (
        <div className="absolute inset-0 flex items-center justify-center text-xs text-muted">
          Página {index + 1}…
        </div>
      )}
      <img
        src={src}
        alt={`Página ${index + 1}`}
        loading="lazy"
        decoding="async"
        draggable={false}
        onLoad={() => setState("ok")}
        onError={() => setState("error")}
        className="block w-full select-none"
        style={prefs.keep_aspect ? { height: "auto" } : { height: "100vh", objectFit: "fill" }}
      />
    </div>
  );
}
