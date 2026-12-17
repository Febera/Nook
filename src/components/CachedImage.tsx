import { useState } from "react";
import { imageSrc } from "../lib/img";

interface Props {
  url: string | null | undefined;
  alt: string;
  className?: string;
}

/**
 * Imagem servida pelo cache do Rust. `loading="lazy"` faz o WebView só pedir
 * quando ela está perto da área visível, então só o que aparece é baixado.
 */
export function CachedImage({ url, alt, className = "" }: Props) {
  const [state, setState] = useState<"loading" | "ok" | "error">("loading");

  if (!url) return <Placeholder alt={alt} className={className} />;
  if (state === "error") return <Placeholder alt={alt} className={className} broken />;

  return (
    <div className={`relative overflow-hidden bg-panel-2 ${className}`}>
      {state === "loading" && <div className="absolute inset-0 animate-pulse bg-panel-2" />}
      <img
        src={imageSrc(url)}
        alt={alt}
        loading="lazy"
        decoding="async"
        draggable={false}
        onLoad={() => setState("ok")}
        onError={() => setState("error")}
        className={`h-full w-full object-cover transition-opacity duration-300 ${state === "ok" ? "opacity-100" : "opacity-0"}`}
      />
    </div>
  );
}

function Placeholder({ alt, className, broken }: { alt: string; className: string; broken?: boolean }) {
  return (
    <div className={`flex items-center justify-center bg-panel-2 p-3 text-center text-xs text-muted ${className}`}>
      {broken ? "Imagem indisponível" : alt}
    </div>
  );
}
