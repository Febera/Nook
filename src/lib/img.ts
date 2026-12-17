import { convertFileSrc } from "@tauri-apps/api/core";

/**
 * Converte a URL remota numa URL do protocolo `mangaimg` (servida pelo cache em disco do Rust).
 * Windows: http://mangaimg.localhost/<url codificada>.
 */
export function imageSrc(remote: string): string {
  return convertFileSrc(remote, "mangaimg");
}
