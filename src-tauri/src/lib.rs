//! Raiz de composição: monta fontes, banco e cache e expõe tudo ao frontend.

mod commands;
mod janitor;
mod protocol;
mod startup;
mod state;
mod tray;
mod updater;

use tauri::Manager;
use tracing_subscriber::EnvFilter;

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,leitor_mangas_lib=debug")),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![startup::AUTOSTART_ARG]),
        ))
        .manage(updater::UpdateGuard::default())
        .on_window_event(tray::on_window_event)
        .register_asynchronous_uri_scheme_protocol(protocol::SCHEME, |ctx, request, responder| {
            protocol::handle(ctx.app_handle(), &request, responder);
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            tracing::info!(data = %data_dir.display(), cache = %cache_dir.display(), "pastas do app");
            let state = tauri::async_runtime::block_on(state::AppState::build(&data_dir, &cache_dir))?;
            app.manage(state);
            tray::setup(app.handle())?;

            // A janela nasce escondida (`visible: false`): aparece aqui, a menos que o Windows
            // tenha aberto o app e o usuário prefira começar só na bandeja.
            let settings = tauri::async_runtime::block_on(app.state::<state::AppState>().library.settings())
                .unwrap_or_default();
            startup::apply_autostart(app.handle(), settings.start_with_windows);
            if !(startup::launched_by_windows() && settings.start_minimized) {
                tray::show_main(app.handle());
            }
            updater::spawn(app.handle().clone());
            janitor::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::add_manga,
            commands::list_library,
            commands::get_manga,
            commands::refresh_manga,
            commands::remove_manga,
            commands::set_list,
            commands::mark_viewed,
            commands::get_comick,
            commands::link_comick,
            commands::chapter_pages,
            commands::chapter_pages_fallback,
            commands::check_updates_now,
            commands::update_status,
            commands::open_chapter,
            commands::prefetch_chapter,
            commands::finish_chapter,
            commands::set_chapter_read,
            commands::get_reader_prefs,
            commands::set_reader_prefs,
            commands::cache_stats,
            commands::get_settings,
            commands::save_settings,
            commands::switch_source,
            commands::clear_cache,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Tauri");
}
