import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect } from "react";
import { toast } from "./toast";

/** F11 liga/desliga a tela cheia (em qualquer página). */
export function useFullscreenKey() {
  useEffect(() => {
    async function onKey(e: KeyboardEvent) {
      if (e.key !== "F11") return;
      e.preventDefault();
      try {
        const win = getCurrentWindow();
        await win.setFullscreen(!(await win.isFullscreen()));
      } catch (err) {
        toast(`Não consegui alternar a tela cheia: ${String(err)}`, "error");
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
