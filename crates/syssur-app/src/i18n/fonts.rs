//! Cross-platform CJK (Japanese, Simplified Chinese, Korean) font loader for `egui`.
//!
//! - **Native desktop:** Probes OS-installed fonts (e.g. `NotoSansCJK-Regular.ttc` or
//!   platform fallbacks, plus `fc-match` on Linux) on a background thread without blocking UI startup.
//! - **WebAssembly:** Lazily fetches CJK fonts only when a CJK locale is active, trying optional
//!   same-origin `./fonts/...` first and falling back to Google Fonts CDN (`jsDelivr`), verifying
//!   SFNT/TTC magic bytes before applying to `egui::Context::set_fonts`.

use super::Locale;
use egui::{FontData, FontDefinitions, FontFamily};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};

const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.otf");

/// Builds the base `egui::FontDefinitions` using bundled SIL-OFL `Inter-Regular`
/// as primary UI font (with `Ubuntu-Light` / `Hack` fallback).
pub fn base_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let name = "syssur_inter".to_owned();
    fonts
        .font_data
        .insert(name.clone(), Arc::new(FontData::from_static(INTER_REGULAR)));
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, name);
    }
    fonts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CjkScript {
    Japanese,
    SimplifiedChinese,
    Korean,
}

#[derive(Clone, Debug)]
struct CachedFontPayload {
    bytes: Arc<Vec<u8>>,
    face_index: u32,
    mono_index: Option<u32>,
}

type FontLoadOutcome = Result<(Vec<u8>, u32, Option<u32>), String>;

/// Validates TrueType / OpenType / OpenType Collection SFNT header magic bytes
/// so HTML error pages or corrupt responses are rejected cleanly.
pub fn has_valid_font_magic(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    matches!(
        &bytes[0..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"ttcf" | b"true"
    )
}

/// Builds `egui::FontDefinitions` with CJK proportional and monospace fallbacks
/// appended after the bundled `Inter` + default fonts.
pub fn build_font_definitions_with_cjk(
    bytes: Arc<Vec<u8>>,
    face_index: u32,
    mono_index: Option<u32>,
) -> FontDefinitions {
    let mut fonts = base_font_definitions();
    let blob: egui::epaint::text::Blob = bytes;
    let prop_name = "syssur_cjk_proportional".to_owned();
    fonts.font_data.insert(
        prop_name.clone(),
        Arc::new(FontData::from_blob(blob.clone(), face_index)),
    );

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.push(prop_name.clone());
    }

    let mono_key = match mono_index.filter(|&idx| idx != face_index) {
        Some(idx) => {
            let name = "syssur_cjk_mono".to_owned();
            fonts
                .font_data
                .insert(name.clone(), Arc::new(FontData::from_blob(blob, idx)));
            name
        }
        None => prop_name,
    };

    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.push(mono_key);
    }

    fonts
}

#[derive(Default)]
pub struct CjkFontManager {
    applied_script: Option<CjkScript>,
    cached: BTreeMap<CjkScript, CachedFontPayload>,
    in_flight: Option<(CjkScript, mpsc::Receiver<FontLoadOutcome>)>,
    failed_scripts: BTreeSet<CjkScript>,
    last_error: Option<String>,
}

impl CjkFontManager {
    pub fn is_loading(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn has_any_cjk_font(&self) -> bool {
        self.applied_script.is_some() || !self.cached.is_empty()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn cached_font_bytes_for_script(&self, script: CjkScript) -> Option<Arc<Vec<u8>>> {
        self.cached.get(&script).map(|p| p.bytes.clone())
    }

    pub fn poll_and_ensure(&mut self, ctx: &egui::Context, locale: Locale, settings_open: bool) {
        if cfg!(test) {
            return;
        }

        // 1. Poll any finished background fetch/load.
        let mut completed: Option<(CjkScript, FontLoadOutcome)> = None;
        if let Some((script, ref rx)) = self.in_flight {
            if let Ok(res) = rx.try_recv() {
                completed = Some((script, res));
            }
        }
        if let Some((script, outcome)) = completed {
            self.in_flight = None;
            match outcome {
                Ok((bytes, face_index, mono_index)) => {
                    self.last_error = None;
                    self.failed_scripts.remove(&script);
                    let payload = CachedFontPayload {
                        bytes: Arc::new(bytes),
                        face_index,
                        mono_index,
                    };
                    self.cached.insert(script, payload);
                    self.apply_script(ctx, script);
                }
                Err(err) => {
                    self.last_error = Some(err);
                    self.failed_scripts.insert(script);
                }
            }
        }

        // 2. Determine which CJK script should be active or preloaded.
        let desired = if let Some(script) = locale.cjk_script() {
            Some(script)
        } else if cfg!(not(target_arch = "wasm32")) && settings_open && !self.has_any_cjk_font() {
            // On desktop, preload a local system CJK font when Settings opens so CJK autonyms
            // render in the language dropdown without downloading anything.
            Some(CjkScript::Japanese)
        } else {
            None
        };

        let Some(target_script) = desired else {
            return;
        };

        if self.applied_script == Some(target_script) {
            return;
        }
        if self.cached.contains_key(&target_script) {
            self.apply_script(ctx, target_script);
            return;
        }
        if self.in_flight.is_some() || self.failed_scripts.contains(&target_script) {
            return;
        }

        self.start_load(ctx, target_script);
    }

    fn apply_script(&mut self, ctx: &egui::Context, script: CjkScript) {
        let Some(payload) = self.cached.get(&script) else {
            return;
        };
        let defs = build_font_definitions_with_cjk(
            payload.bytes.clone(),
            payload.face_index,
            payload.mono_index,
        );
        ctx.set_fonts(defs);
        self.applied_script = Some(script);
    }

    fn start_load(&mut self, ctx: &egui::Context, script: CjkScript) {
        let (tx, rx) = mpsc::channel();
        self.in_flight = Some((script, rx));
        let ctx_clone = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                let res = probe_and_read_native_cjk(script);
                let _ = tx.send(res);
                ctx_clone.request_repaint();
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            let urls = wasm_font_urls(script);
            fetch_wasm_font_fallback(urls, 0, tx, ctx_clone);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_candidate_paths(script: CjkScript) -> Vec<(String, u32, Option<u32>)> {
    let (ttc_idx, mono_idx) = match script {
        CjkScript::Japanese => (0, Some(5)),
        CjkScript::Korean => (1, Some(6)),
        CjkScript::SimplifiedChinese => (2, Some(7)),
    };

    let mut out = Vec::new();
    // Standard Linux Noto CJK collection paths
    for p in [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Medium.ttc",
    ] {
        out.push((p.to_string(), ttc_idx, mono_idx));
    }

    // Script-specific static TTF/OTF paths across Linux, macOS, and Windows
    let specifics: &[&str] = match script {
        CjkScript::Japanese => &[
            "/usr/share/fonts/opentype/noto/NotoSansJP-Regular.otf",
            "/usr/share/fonts/truetype/noto/NotoSansJP-Regular.ttf",
            "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "C:\\Windows\\Fonts\\YuGothR.ttc",
            "C:\\Windows\\Fonts\\meiryo.ttc",
        ],
        CjkScript::SimplifiedChinese => &[
            "/usr/share/fonts/opentype/noto/NotoSansSC-Regular.otf",
            "/usr/share/fonts/truetype/noto/NotoSansSC-Regular.ttf",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simsun.ttc",
        ],
        CjkScript::Korean => &[
            "/usr/share/fonts/opentype/noto/NotoSansKR-Regular.otf",
            "/usr/share/fonts/truetype/noto/NotoSansKR-Regular.ttf",
            "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "C:\\Windows\\Fonts\\malgun.ttf",
        ],
    };
    for p in specifics {
        out.push(((*p).to_string(), 0, None));
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn probe_and_read_native_cjk(script: CjkScript) -> FontLoadOutcome {
    for (path_str, idx, mono_idx) in native_candidate_paths(script) {
        let path = std::path::Path::new(&path_str);
        if path.is_file() {
            if let Ok(bytes) = std::fs::read(path) {
                if has_valid_font_magic(&bytes) {
                    return Ok((bytes, idx, mono_idx));
                }
            }
        }
    }

    // Fallback: ask fontconfig (`fc-match`) on Unix/Linux systems.
    let lang_tag = match script {
        CjkScript::Japanese => ":lang=ja",
        CjkScript::SimplifiedChinese => ":lang=zh-cn",
        CjkScript::Korean => ":lang=ko",
    };
    if let Ok(output) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\t%{index}\n", lang_tag])
        .output()
    {
        if output.status.success() {
            let txt = String::from_utf8_lossy(&output.stdout);
            if let Some((file_part, idx_part)) = txt.trim().split_once('\t') {
                let idx = idx_part.trim().parse::<u32>().unwrap_or(0);
                let path = std::path::Path::new(file_part.trim());
                if path.is_file() {
                    if let Ok(bytes) = std::fs::read(path) {
                        if has_valid_font_magic(&bytes) {
                            return Ok((bytes, idx, None));
                        }
                    }
                }
            }
        }
    }

    Err(format!("No system CJK font found for {script:?}"))
}

#[cfg(target_arch = "wasm32")]
fn wasm_font_urls(script: CjkScript) -> Vec<&'static str> {
    match script {
        CjkScript::Japanese => vec![
            "./fonts/NotoSansJP-Regular.ttf",
            "https://cdn.jsdelivr.net/gh/google/fonts@main/ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf",
        ],
        CjkScript::SimplifiedChinese => vec![
            "./fonts/NotoSansSC-Regular.ttf",
            "https://cdn.jsdelivr.net/gh/google/fonts@main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
        ],
        CjkScript::Korean => vec![
            "./fonts/NotoSansKR-Regular.ttf",
            "https://cdn.jsdelivr.net/gh/google/fonts@main/ofl/notosanskr/NotoSansKR%5Bwght%5D.ttf",
        ],
    }
}

#[cfg(target_arch = "wasm32")]
fn fetch_wasm_font_fallback(
    urls: Vec<&'static str>,
    index: usize,
    tx: mpsc::Sender<FontLoadOutcome>,
    ctx: egui::Context,
) {
    let Some(&url) = urls.get(index) else {
        let _ = tx.send(Err("All CJK font download sources failed".to_string()));
        ctx.request_repaint();
        return;
    };
    let req = ehttp::Request::get(url);
    ehttp::fetch(req, move |res| match res {
        Ok(resp) if resp.ok && has_valid_font_magic(&resp.bytes) => {
            let _ = tx.send(Ok((resp.bytes, 0, None)));
            ctx.request_repaint();
        }
        _ => {
            fetch_wasm_font_fallback(urls, index + 1, tx, ctx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_font_definitions_installs_inter_first() {
        let defs = base_font_definitions();
        assert!(defs.font_data.contains_key("syssur_inter"));
        let prop = defs.families.get(&FontFamily::Proportional).unwrap();
        assert_eq!(prop.first().map(String::as_str), Some("syssur_inter"));
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                ui.label("Syssur Modern UI — Inter");
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn font_magic_validation_accepts_ttf_otf_ttc_and_rejects_html() {
        assert!(has_valid_font_magic(&[
            0x00, 0x01, 0x00, 0x00, 0, 1, 2, 3, 4, 5, 6, 7
        ]));
        assert!(has_valid_font_magic(b"OTTO00001234"));
        assert!(has_valid_font_magic(b"ttcf00001234"));
        assert!(has_valid_font_magic(b"true00001234"));
        assert!(!has_valid_font_magic(b"<!DOCTYPE html><html></html>"));
        assert!(!has_valid_font_magic(b"short"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cjk_font_definitions_render_jp_zh_ko_in_egui_without_panic() {
        let ctx = egui::Context::default();
        for script in [
            CjkScript::Japanese,
            CjkScript::SimplifiedChinese,
            CjkScript::Korean,
        ] {
            if let Ok((bytes, face_idx, mono_idx)) = probe_and_read_native_cjk(script) {
                let defs = build_font_definitions_with_cjk(Arc::new(bytes), face_idx, mono_idx);
                ctx.set_fonts(defs);
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 240.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    ui.label("日本語 / 简体中文 / 한국어");
                });
                out.textures_delta.clear();
            }
        }
    }
}
