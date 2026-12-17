import { useEffect, useRef } from "react";

/**
 * Chama `onEnter` quando o elemento entra na área visível (ampliada por `rootMargin`).
 * Devolve a ref para colocar no elemento.
 */
export function useInView<T extends Element>(onEnter: () => void, rootMargin = "0px", enabled = true) {
  const ref = useRef<T>(null);
  const cb = useRef(onEnter);
  cb.current = onEnter;

  useEffect(() => {
    const el = ref.current;
    if (!el || !enabled) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && cb.current(), {
      rootMargin,
    });
    io.observe(el);
    return () => io.disconnect();
  }, [rootMargin, enabled]);

  return ref;
}
