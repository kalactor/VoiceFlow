use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};

pub fn setup_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let quit = MenuItemBuilder::new("Quit").id("quit").build(app)?;
    let settings = MenuItemBuilder::new("Settings").id("settings").build(app)?;
    let menu = MenuBuilder::new(app).items(&[&settings, &quit]).build()?;

    // Decode embedded PNG icon (compile-time include)
    let icon_bytes = include_bytes!("../icons/32x32.png");
    let img = image::load_from_memory(icon_bytes)?;
    let rgba = img.to_rgba8().into_raw();
    let width = img.width();
    let height = img.height();
    let icon = tauri::image::Image::new_owned(rgba, width, height);

    let _tray = TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "quit" => {
                crate::graceful_shutdown(app);
            }
            "settings" => {
                app.emit("open-settings", ()).ok();
                if let Some(main) = app.get_webview_window("main") {
                    if let Err(e) = main.show() {
                        tracing::warn!("tray: failed to show main window: {}", e);
                    }
                    if let Err(e) = main.unminimize() {
                        tracing::warn!("tray: failed to unminimize main window: {}", e);
                    }
                    if let Err(e) = main.set_focus() {
                        tracing::warn!("tray: failed to focus main window: {}", e);
                    }
                }
            }
            _ => {}
        })
        .build(app)?;

    Ok(())
}

pub fn show_already_running(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        if let Err(e) = main.show() {
            tracing::warn!("single-instance: failed to show main window: {}", e);
        }
        if let Err(e) = main.unminimize() {
            tracing::warn!("single-instance: failed to unminimize main window: {}", e);
        }
        if let Err(e) = main.set_focus() {
            tracing::warn!("single-instance: failed to focus main window: {}", e);
        }
    }
}
