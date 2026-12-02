// Sem janela de console no executável final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod commands;
mod instance;
mod layout;
mod monitor;
mod state;
mod usage;

use tauri::{Manager, WindowEvent};

fn main() {
    // Uma instância por pasta de dados: se o Hub já está aberto, traz a janela dele e sai.
    if !instance::acquire() {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state::Shared::default())
        .setup(|app| {
            let handle = app.handle().clone();

            let settings_path = match accounts::profile_dir() {
                Some(dir) => dir.join("settings.json"),
                None => app.path().app_config_dir()?.join("settings.json"),
            };
            {
                let st = app.state::<state::Shared>();
                st.0.lock().unwrap().load_settings(settings_path);
            }

            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("PokeAFK Hub")
                .inner_size(1440.0, 900.0)
                .min_inner_size(960.0, 640.0)
                .center()
                .build()?;
            accounts::create_ui(&handle)?;
            accounts::apply_theme(&handle);

            // Redimensionar chega na thread principal: o reposicionamento roda numa thread
            // própria, porque ele espera respostas da thread principal.
            let events_app = handle.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } = event {
                    let app = events_app.clone();
                    std::thread::spawn(move || accounts::apply_layout(&app));
                }
            });

            let start_app = handle.clone();
            std::thread::spawn(move || accounts::start_all(&start_app));
            monitor::start(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::add_account,
            commands::rename_account,
            commands::set_account_icon,
            commands::get_account_icon,
            commands::remove_account,
            commands::logout_account,
            commands::set_muted,
            commands::set_all_muted,
            commands::reload_account,
            commands::reload_all,
            commands::set_layout,
            commands::set_game_scale,
            commands::set_theme,
            commands::focus_account,
            commands::set_overlay,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o PokeAFK Hub")
        .run(|app, event| {
            // Fechar a janela principal encerra o app inteiro, em ordem: espera o navegador do
            // WebView2 terminar antes de sair (ver accounts::shutdown).
            if let tauri::RunEvent::WindowEvent { label, event, .. } = &event {
                if label == "main" {
                    match event {
                        WindowEvent::CloseRequested { api, .. } => {
                            api.prevent_close();
                            let app = app.clone();
                            std::thread::spawn(move || accounts::shutdown(&app));
                        }
                        WindowEvent::Destroyed => app.exit(0),
                        _ => {}
                    }
                }
            }
        });
}
