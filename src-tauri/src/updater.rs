//! Verificação automática: logo após abrir o app e depois no intervalo das Configurações
//! (padrão 30 min; também com a janela na bandeja). Avisa o frontend por eventos e o Windows
//! por notificação (se ligada).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use application::AppError;
use application::updates::UpdateReport;
use domain::ChapterNumber;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_notification::NotificationExt;

use crate::state::AppState;

/// Espera um pouco depois de abrir para a janela aparecer antes de ocupar a rede.
const STARTUP_DELAY: Duration = Duration::from_secs(5);

/// Evento com o resultado de cada verificação (o frontend recarrega a biblioteca).
pub const EVENT_DONE: &str = "updates://done";
/// Evento quando começa/termina (para o botão "Verificar agora").
pub const EVENT_RUNNING: &str = "updates://running";

/// Impede duas verificações ao mesmo tempo (automática + botão).
pub struct UpdateGuard {
    running: AtomicBool,
    last: std::sync::Mutex<Option<UpdateReport>>,
    interval_minutes: AtomicU32,
    /// Acordado quando as Configurações mudam o intervalo (recomeça a espera com o novo valor).
    reschedule: tokio::sync::Notify,
}

impl Default for UpdateGuard {
    fn default() -> Self {
        Self {
            running: AtomicBool::new(false),
            last: std::sync::Mutex::default(),
            interval_minutes: AtomicU32::new(30),
            reschedule: tokio::sync::Notify::new(),
        }
    }
}

#[derive(Serialize, Clone)]
pub struct UpdateStatus {
    pub running: bool,
    pub last: Option<UpdateReport>,
    pub interval_minutes: u64,
}

impl UpdateGuard {
    pub fn status(&self) -> UpdateStatus {
        UpdateStatus {
            running: self.running.load(Ordering::SeqCst),
            last: self.last.lock().expect("lock").clone(),
            interval_minutes: u64::from(self.interval_minutes.load(Ordering::SeqCst)),
        }
    }

    pub fn set_interval(&self, minutes: u32) {
        if self.interval_minutes.swap(minutes, Ordering::SeqCst) != minutes {
            self.reschedule.notify_one();
        }
    }
}

pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        if let Ok(s) = app.state::<AppState>().library.settings().await {
            app.state::<UpdateGuard>()
                .interval_minutes
                .store(s.check_interval_minutes, Ordering::SeqCst);
        }
        tokio::time::sleep(STARTUP_DELAY).await;
        loop {
            if let Err(e) = run(&app).await {
                tracing::warn!(error = %e, "verificação automática falhou");
            }
            // Espera o intervalo; se ele mudar no meio, recomeça a contagem com o novo valor.
            let guard = app.state::<UpdateGuard>();
            loop {
                let wait = Duration::from_secs(u64::from(guard.interval_minutes.load(Ordering::SeqCst)) * 60);
                tokio::select! {
                    () = tokio::time::sleep(wait) => break,
                    () = guard.reschedule.notified() => {}
                }
            }
        }
    });
}

/// Faz uma verificação (ou devolve `None` se já houver uma em andamento).
pub async fn run<R: Runtime>(app: &AppHandle<R>) -> Result<Option<UpdateReport>, AppError> {
    let state = app.state::<AppState>();
    let guard = app.state::<UpdateGuard>();
    if guard.running.swap(true, Ordering::SeqCst) {
        return Ok(None);
    }
    let _ = app.emit(EVENT_RUNNING, true);
    let result = state.library.check_updates().await;
    guard.running.store(false, Ordering::SeqCst);
    let _ = app.emit(EVENT_RUNNING, false);

    let report = result?;
    *guard.last.lock().expect("lock") = Some(report.clone());
    let _ = app.emit(EVENT_DONE, &report);
    if state.library.settings().await.is_ok_and(|s| s.notifications) {
        notify(app, &report);
    }
    Ok(Some(report))
}

fn fmt(n: ChapterNumber) -> String {
    let v = n.value();
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

/// Notificação do Windows só para "Acompanhando" (o mesmo critério do carrossel).
fn notify<R: Runtime>(app: &AppHandle<R>, report: &UpdateReport) {
    let items: Vec<_> = report.following().collect();
    let (title, body) = match items.as_slice() {
        [] => return,
        [one] => (
            format!("Capítulo novo: {}", one.title),
            if one.unread > 1 {
                format!("{} capítulos para ler (até o {})", one.unread, fmt(one.latest))
            } else {
                format!("Capítulo {} disponível", fmt(one.latest))
            },
        ),
        many => (
            format!("{} mangás com capítulos novos", many.len()),
            many.iter()
                .map(|n| format!("{} · cap. {}", n.title, fmt(n.latest)))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    };
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::warn!(error = %e, "não consegui mostrar a notificação");
    }
}
