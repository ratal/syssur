//! `syssur-app`: Pure Rust `egui` + `wgpu` (`eframe` + `egui_dock` + `rstar` + `ewebsock`)
//! desktop and browser/WASM MBSE editor for SysML v2.
//!
//! Layout architecture: SysON-style minimal shell with collapsible, fixed-pixel resizable
//! Left Explorer (`255px`) and Right `[Details | .sysml Code]` Inspector (`340px`), framing
//! a central multi-tab `DockArea` (Diagrams + Traceability) that alone scales with the OS window.

mod app;
mod canvas;
mod catalog;
mod i18n;
mod io;
mod llm;
mod ui;
mod views;

use app::SyssurApp;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_maximized(true),
        ..Default::default()
    };
    let initial_path = std::env::args_os().nth(1);
    eframe::run_native(
        "Syssur — SysML v2 Systems Modeling",
        options,
        Box::new(move |_cc| {
            let mut app = SyssurApp::default();
            if let Some(arg) = initial_path {
                let _ = app.open_from_path(std::path::Path::new(&arg));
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
                Box::new(|_cc| Ok(Box::new(SyssurApp::default()))),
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

