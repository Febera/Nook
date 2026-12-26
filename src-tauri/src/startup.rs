//! Início com o Windows: registra (ou remove) o app na chave `Run` do usuário.
//! Não precisa de administrador. O Windows abre o app com o argumento [`AUTOSTART_ARG`],
//! que é o que diferencia "abriu com o Windows" de "abri eu mesmo" (este sempre mostra a janela).

use tauri::{AppHandle, Runtime};
use tauri_plugin_autostart::ManagerExt;

/// Argumento passado pelo Windows ao iniciar o app no login.
pub const AUTOSTART_ARG: &str = "--autostart";

/// Este processo foi aberto pelo Windows no login?
pub fn launched_by_windows() -> bool {
    std::env::args().any(|a| a == AUTOSTART_ARG)
}

/// Deixa o registro do Windows igual à configuração. Chamado ao abrir o app (reescreve o
/// caminho do executável, caso ele tenha mudado de lugar) e ao salvar as configurações.
pub fn apply_autostart<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let launcher = app.autolaunch();
    let result = if enabled {
        launcher.enable()
    } else if launcher.is_enabled().unwrap_or(false) {
        launcher.disable()
    } else {
        return;
    };
    if let Err(e) = result {
        tracing::warn!(error = %e, enabled, "não consegui atualizar o início com o Windows");
    }
}
