import { useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { api, type UpdateReport, type UpdateStatus } from "./api";

/**
 * Escuta as verificações do Rust (automáticas a cada 30 min ou pelo botão) e recarrega a
 * biblioteca quando terminam. Fica montado o tempo todo (no Shell).
 */
export function useUpdateEvents() {
  const qc = useQueryClient();
  useEffect(() => {
    const offDone = listen<UpdateReport>("updates://done", (e) => {
      qc.setQueryData<UpdateStatus>(["update-status"], (old) => ({
        interval_minutes: old?.interval_minutes ?? 30,
        running: false,
        last: e.payload,
      }));
      qc.invalidateQueries({ queryKey: ["library"] });
      qc.invalidateQueries({ queryKey: ["manga"] });
    });
    const offRunning = listen<boolean>("updates://running", (e) => {
      qc.setQueryData<UpdateStatus>(["update-status"], (old) =>
        old ? { ...old, running: e.payload } : { running: e.payload, last: null, interval_minutes: 30 },
      );
    });
    return () => {
      offDone.then((f) => f());
      offRunning.then((f) => f());
    };
  }, [qc]);
}

export function useUpdateStatus() {
  return useQuery({ queryKey: ["update-status"], queryFn: api.updateStatus, staleTime: Infinity });
}
