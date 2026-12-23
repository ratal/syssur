//! `syssur-app`: Pure Rust `egui` + `wgpu` (`eframe` + `egui_dock` + `rstar` + `ewebsock`)
//! desktop and browser/WASM MBSE editor for SysML v2.
//!
//! Layout architecture: Option A IDE shell with Activity Rail (`42px`), Top Bar with
//! `Ctrl+K` Command Palette trigger, collapsible Left Explorer (`255px`), Right
//! `[Details | .sysml Code | AI]` Inspector (`340px`), central `DockArea`, and `24px` Status Bar.

mod app;
mod canvas;
mod catalog;
mod i18n;
mod io;
mod llm;
mod ui;
mod views;
pub(crate) mod vscode;

use app::SyssurApp;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let initial_path = std::env::args_os().nth(1);
    if let Some(ref arg) = initial_path {
        if arg == "--version" {
            println!("syssur-app {}", syssur_model::version::LONG_VERSION);
            return Ok(());
        }
        if arg == "-V" {
            println!("syssur-app {}", syssur_model::version::APP_VERSION);
            return Ok(());
        }
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1440.0, 900.0])
        .with_maximized(true)
        .with_app_id("syssur");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon_256.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Syssur — SysML v2 Systems Modeling",
        options,
        Box::new(move |_cc| {
            let mut app = SyssurApp::default();
            if let Some(arg) = initial_path {
                if let Err(error) = app.open_from_path(std::path::Path::new(&arg)) {
                    app.status_line = format!(
                        "Failed to open {}: {error}",
                        std::path::Path::new(&arg).display()
                    );
                }
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    let web_options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("no window")
            .document()
            .expect("no document");
        let canvas = document
            .get_element_by_id("syssur_canvas")
            .expect("missing syssur_canvas")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("not a canvas");
        let start_result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|_cc| Ok(Box::new(SyssurApp::new_web()))),
            )
            .await;
        if let Some(loading) = document.get_element_by_id("syssur_loading") {
            match start_result {
                Ok(()) => loading.remove(),
                Err(err) => {
                    loading.set_text_content(Some(&format!(
                        "Failed to start Syssur WebGL canvas: {err:?}"
                    )));
                }
            }
        }
    });
}
