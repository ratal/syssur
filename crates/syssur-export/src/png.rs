use crate::svg::{export_svg, SvgOptions};
use crate::{DiagramScene, ExportTheme};
use std::sync::{Arc, OnceLock};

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

fn shared_fontdb() -> &'static Arc<resvg::usvg::fontdb::Database> {
    static DB: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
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
            .skip(before_count)
            .next()
            .and_then(|f| f.families.first().map(|(name, _)| name.clone()));

        if let Some(ref sans) = sans_family {
            db.set_sans_serif_family(sans);
        }
        if let Some(ref mono) = mono_family {
            db.set_monospace_family(mono);
        }
        Arc::new(db)
    })
}

pub fn export_png(scene: &DiagramScene, opts: &PngOptions) -> Result<Vec<u8>, String> {
    let svg_str = export_svg(
        scene,
        &SvgOptions {
            theme: opts.theme,
            padding: opts.padding,
        },
    );

    let usvg_opts = resvg::usvg::Options {
        fontdb: shared_fontdb().clone(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg_str, &usvg_opts)
        .map_err(|e| format!("SVG parse error: {e}"))?;

    let svg_size = tree.size();
    let req_scale = opts.scale.clamp(0.5, 4.0);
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
    pixmap
        .encode_png()
        .map_err(|e| format!("PNG encode error: {e}"))
}
