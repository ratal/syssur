use crate::svg::{export_svg, SvgOptions};
use crate::{DiagramScene, ExportTheme};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct PngOptions {
    pub theme: ExportTheme,
    pub padding: f32,
    pub scale: f32,
}

impl Default for PngOptions {
    fn default() -> Self {
        Self {
            theme: ExportTheme::Light,
            padding: 28.0,
            scale: 2.0,
        }
    }
}

fn base_fontdb() -> resvg::usvg::fontdb::Database {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
    let sans_family = db
        .faces()
        .next()
        .and_then(|f| f.families.first().map(|(name, _)| name.clone()));
    let before_count = db.len();
    db.load_font_data(epaint_default_fonts::HACK_REGULAR.to_vec());
    let mono_family = db
        .faces()
        .nth(before_count)
        .and_then(|f| f.families.first().map(|(name, _)| name.clone()));

    if let Some(ref sans) = sans_family {
        db.set_sans_serif_family(sans);
    }
    if let Some(ref mono) = mono_family {
        db.set_monospace_family(mono);
    }
    db
}

fn shared_font_resolver() -> &'static resvg::usvg::FontdbResolver {
    static RESOLVER: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    RESOLVER.get_or_init(|| resvg::usvg::FontdbResolver::new(base_fontdb))
}

#[cfg(not(target_arch = "wasm32"))]
fn shared_system_font_resolver() -> &'static resvg::usvg::FontdbResolver {
    static SYS_RESOLVER: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    SYS_RESOLVER.get_or_init(|| {
        resvg::usvg::FontdbResolver::new(|| {
            let mut db = base_fontdb();
            let candidates = [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/noto/NotoSansKR-Regular.ttf",
                "/usr/share/fonts/truetype/noto/NotoSansJP-Regular.ttf",
                "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "C:\\Windows\\Fonts\\malgun.ttf",
                "C:\\Windows\\Fonts\\YuGothR.ttc",
            ];
            for path in candidates {
                if let Ok(bytes) = std::fs::read(path) {
                    db.load_font_data(bytes);
                    break;
                }
            }
            db
        })
    })
}

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x1100..=0x11FF
                | 0x2E80..=0x9FFF
                | 0xAC00..=0xD7AF
                | 0xF900..=0xFAFF
                | 0xFF00..=0xFFEF
        )
    })
}

/// Parses an SVG string into a flattened `resvg::usvg::Tree` ready for either
/// native PDF vector translation or PNG rasterization.
pub fn parse_svg_tree(
    svg_str: &str,
    extra_font_bytes: Option<&[u8]>,
) -> Result<resvg::usvg::Tree, String> {
    let usvg_opts = resvg::usvg::Options::default();
    let custom_resolver;
    let font: &dyn resvg::usvg::FontResolver = if let Some(bytes) = extra_font_bytes {
        let owned = bytes.to_vec();
        custom_resolver = resvg::usvg::FontdbResolver::new(move || {
            let mut db = base_fontdb();
            db.load_font_data(owned);
            db
        });
        &custom_resolver
    } else {
        #[cfg(not(target_arch = "wasm32"))]
        if contains_cjk(svg_str) {
            shared_system_font_resolver()
        } else {
            shared_font_resolver()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = contains_cjk(svg_str);
            shared_font_resolver()
        }
    };
    let resolvers = resvg::usvg::Resolvers {
        font,
        ..Default::default()
    };
    resvg::usvg::Tree::from_str(svg_str, &usvg_opts, &resolvers)
        .map_err(|e| format!("SVG parse error: {e}"))
}

/// Rasterizes an arbitrary SVG string to PNG bytes, returning `(width_px, height_px, png_bytes)`.
pub fn rasterize_svg_to_png_with_size(
    svg_str: &str,
    scale: f32,
    extra_font_bytes: Option<&[u8]>,
) -> Result<(u32, u32, Vec<u8>), String> {
    let tree = parse_svg_tree(svg_str, extra_font_bytes)?;
    let svg_size = tree.size();
    let req_scale = scale.clamp(0.5, 4.0);
    let max_dim = 8192.0f32;
    let cap_scale_w = max_dim / svg_size.width().max(1.0);
    let cap_scale_h = max_dim / svg_size.height().max(1.0);
    let eff_scale = req_scale.min(cap_scale_w).min(cap_scale_h).max(0.1);

    let px_w = (svg_size.width() * eff_scale).ceil().max(1.0) as u32;
    let px_h = (svg_size.height() * eff_scale).ceil().max(1.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h)
        .ok_or_else(|| format!("Failed to allocate {px_w}x{px_h} PNG pixel buffer"))?;
    let transform = resvg::tiny_skia::Transform::from_scale(eff_scale, eff_scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let bytes = pixmap
        .encode_png()
        .map_err(|e| format!("PNG encode error: {e}"))?;
    Ok((px_w, px_h, bytes))
}

pub fn export_png(scene: &DiagramScene, opts: &PngOptions) -> Result<Vec<u8>, String> {
    let svg_str = export_svg(
        scene,
        &SvgOptions {
            theme: opts.theme,
            padding: opts.padding,
        },
    );
    let (_, _, bytes) = rasterize_svg_to_png_with_size(&svg_str, opts.scale, None)?;
    Ok(bytes)
}
