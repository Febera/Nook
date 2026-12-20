//! Limpeza periódica do cache de páginas: apaga o que é de mangá que ficou parado além do
//! tempo das Configurações (padrão 24 h). Roda ao abrir o app e depois de meia em meia hora
//! (também com a janela na bandeja).

use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use crate::state::AppState;

const INTERVAL: Duration = Duration::from_secs(30 * 60);

pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        loop {
            if let Some(state) = app.try_state::<AppState>() {
                match state.library.settings().await {
                    Ok(settings) => {
                        let n = state.purge_idle_cache(settings.cache_ttl_hours);
                        if n > 0 {
                            tracing::info!(chapters = n, "cache: páginas de mangás parados apagadas");
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, "limpeza do cache: não consegui ler as configurações"),
                }
            }
            tokio::time::sleep(INTERVAL).await;
        }
    });
}
