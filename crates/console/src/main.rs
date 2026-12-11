// No console window behind the app in a release build on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! `dr-console`: the Evidence Console desktop app.

use dr_console::{ConsoleApp, icon};
use std::sync::Arc;

/// Which renderer to try first. On Windows wgpu (Direct3D 12, with its
/// software adapter) survives Remote Desktop where OpenGL usually does not;
/// elsewhere OpenGL is the dependable default. `DR_CONSOLE_RENDERER=glow` or
/// `=wgpu` forces one, which is also how a failed start retries.
fn renderer() -> eframe::Renderer {
    match std::env::var("DR_CONSOLE_RENDERER").as_deref() {
        Ok("glow") => eframe::Renderer::Glow,
        Ok("wgpu") => eframe::Renderer::Wgpu,
        _ if cfg!(windows) => eframe::Renderer::Wgpu,
        _ => eframe::Renderer::Glow,
    }
}

fn other(r: eframe::Renderer) -> &'static str {
    match r {
        eframe::Renderer::Glow => "wgpu",
        eframe::Renderer::Wgpu => "glow",
    }
}

fn main() {
    let r = renderer();
    let options = eframe::NativeOptions {
        renderer: r,
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("Evidence Console {}", dr_run::VERSION))
            .with_app_id("dr-console")
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([980.0, 620.0])
            .with_icon(Arc::new(icon::window_icon())),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Evidence Console",
        options,
        Box::new(|cc| Ok(Box::new(ConsoleApp::new(&cc.egui_ctx)))),
    );
    if let Err(e) = result {
        // A windowing event loop cannot be created twice in one process, so a
        // renderer that fails to start is retried by relaunching with the
        // other one -- once, and only when the user did not force a choice.
        let forced = std::env::var_os("DR_CONSOLE_RENDERER").is_some();
        let message = format!("Evidence Console could not start with the {r:?} renderer: {e}");
        write_last_error(&message);
        eprintln!("{message}");
        if !forced && let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .env("DR_CONSOLE_RENDERER", other(r))
                .spawn();
        }
        std::process::exit(1);
    }
}

/// A release build on Windows has no console, so a start failure is also
/// written beside the settings file, where it can be found.
fn write_last_error(message: &str) {
    if let Some(dir) =
        dr_console::config::Config::path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("last-start-error.txt"), message);
    }
}
