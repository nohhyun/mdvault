//! Connects the engine to the window.

mod commands;
mod export;
mod keys;
mod menu;
mod previews;
mod print;
mod protocol;
mod state;
mod update;

use state::AppState;
use std::path::PathBuf;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Found::default())
        .on_menu_event(|app, event| menu::chosen(app, event.id().as_ref()))
        .register_asynchronous_uri_scheme_protocol("vault", |context, request, responder| {
            let app = context.app_handle().clone();
            // Reading may wait for a download, which must not block the window.
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol::respond(&app.state(), request.uri().path()));
            });
        })
        .setup(|app| {
            let data = match std::env::var_os("MDVAULT_DATA_DIR") {
                Some(folder) => PathBuf::from(folder),
                None => app.path().app_data_dir()?,
            };
            let state = AppState::new(data, std::env::args().any(|a| a == "--read-only"));
            let (width, height) = state.window();
            app.manage(state);
            // Shows a setting, so the settings come first.
            app.set_menu(menu::build(app.handle())?)?;
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("mdvault")
                .inner_size(width, height)
                .min_inner_size(600.0, 400.0)
                // The window never leaves the app's own page.
                .on_navigation(|url| url.scheme() == "tauri")
                .disable_drag_drop_handler()
                .build()?;
            #[cfg(feature = "smoke")]
            if let Some(script) = std::env::var_os("MDVAULT_SMOKE") {
                let script = std::fs::read_to_string(script)?;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    let _ = window.eval(script);
                });
            }
            #[cfg(not(feature = "smoke"))]
            let _ = window;
            Ok(())
        })
        .on_window_event(|window, event| {
            // The window saves first, then calls `quit`.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.emit("menu", "quit");
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::startup,
            commands::choose_vault,
            commands::save_session,
            commands::quit,
            commands::tree,
            commands::other_files,
            commands::set_in_vault,
            commands::removed,
            commands::read_note,
            commands::save_note,
            commands::create_note,
            commands::create_folder,
            commands::trash,
            commands::plan_rename,
            commands::apply_rename,
            commands::undo_rename,
            commands::finish_rename,
            commands::forget_rename,
            commands::render,
            commands::search,
            commands::quick_open,
            commands::complete_link,
            commands::path_for_link,
            commands::heading_line,
            commands::backlinks,
            commands::open_external,
            commands::open_file,
            commands::reveal,
            commands::release_notes,
            #[cfg(feature = "smoke")]
            commands::choose_menu,
            print::print,
            export::export_files,
            export::export_pdf,
            export::reveal_export,
            update::check_update,
            update::download_update,
            update::install_update,
            update::restart,
        ])
        .build(tauri::generate_context!())
        .expect("the app could not start");
    app.run(|_, _| {});
}
