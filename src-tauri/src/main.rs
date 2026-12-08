#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use nodescope_core::{model::*, Backend};
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, State,
};

#[tauri::command]
fn dashboard(backend: State<'_, Arc<Backend>>) -> Result<Dashboard, String> {
    backend.dashboard()
}
#[tauri::command]
fn save_node(backend: State<'_, Arc<Backend>>, config: NodeConfig) -> Result<NodeConfig, String> {
    backend.save(config)
}
#[tauri::command]
fn remove_node(backend: State<'_, Arc<Backend>>, id: String) -> Result<(), String> {
    backend.remove(&id)
}
#[tauri::command]
fn history(
    backend: State<'_, Arc<Backend>>,
    id: String,
    hours: u32,
) -> Result<Vec<Sample>, String> {
    backend.history(&id, hours)
}
#[tauri::command]
fn save_settings(backend: State<'_, Arc<Backend>>, settings: Settings) -> Result<(), String> {
    backend.settings(&settings)
}
#[tauri::command]
fn acknowledge_alert(backend: State<'_, Arc<Backend>>, id: i64) -> Result<(), String> {
    backend.acknowledge(id)
}
#[tauri::command]
fn ssh_aliases(backend: State<'_, Arc<Backend>>) -> Result<Vec<String>, String> {
    backend.ssh.aliases()
}
#[tauri::command]
fn pause_sampling(backend: State<'_, Arc<Backend>>, paused: bool) {
    backend.pause(paused);
}
#[tauri::command]
async fn refresh_nodes(
    backend: State<'_, Arc<Backend>>,
    ids: Option<Vec<String>>,
) -> Result<Dashboard, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.refresh(ids))
        .await
        .map_err(|error| error.to_string())?
}
#[tauri::command]
async fn test_connection(
    backend: State<'_, Arc<Backend>>,
    config: NodeConfig,
) -> Result<ProbeResult, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.ssh.probe(&config))
        .await
        .map_err(|error| error.to_string())?
}
#[tauri::command]
async fn trust_host(
    backend: State<'_, Arc<Backend>>,
    token: String,
) -> Result<ProbeResult, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.ssh.trust(&token))
        .await
        .map_err(|error| error.to_string())?
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            let backend = Backend::open(directory).map_err(std::io::Error::other)?;
            let backend = Arc::new(backend);
            backend.start_sampler();
            app.manage(backend);
            let show = MenuItem::with_id(app, "show", "打开 NodeScope", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("NodeScope · 算力集群监控")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.unminimize();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            dashboard,
            save_node,
            remove_node,
            history,
            save_settings,
            acknowledge_alert,
            ssh_aliases,
            pause_sampling,
            refresh_nodes,
            test_connection,
            trust_host
        ])
        .run(tauri::generate_context!())
        .expect("NodeScope 启动失败");
}
