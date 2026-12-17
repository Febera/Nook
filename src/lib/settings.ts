import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, errorMessage, type AppSettings } from "./api";
import { toast } from "./toast";

export function useSettings() {
  return useQuery({ queryKey: ["settings"], queryFn: api.getSettings, staleTime: Infinity });
}

/** Salva na hora (otimista); o Rust devolve os valores já corrigidos. */
export function useSaveSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.saveSettings,
    onMutate: (s: AppSettings) => qc.setQueryData(["settings"], s),
    onSuccess: (s) => {
      qc.setQueryData(["settings"], s);
      qc.invalidateQueries({ queryKey: ["reader-prefs"] }); // padrão do leitor pode ter mudado
      qc.invalidateQueries({ queryKey: ["cache"] });
      qc.invalidateQueries({ queryKey: ["update-status"] });
    },
    onError: (e) => {
      toast(errorMessage(e), "error");
      qc.invalidateQueries({ queryKey: ["settings"] });
    },
  });
}
