use gpui::{AssetSource, Result, SharedString};
use std::{borrow::Cow, sync::Arc};

pub const LOGO_SVG_PATH: &str = "icons/fingerbox-logo.svg";
pub const LOGO_PNG_PATH: &str = "icons/fingerbox-logo.png";
const LOGO_SVG_BYTES: &[u8] = include_bytes!("../../../build/logo.svg");
const LOGO_PNG_BYTES: &[u8] = include_bytes!("../../../build/icon.png");

/// Decoded 128x128 RGBA window icon for X11 `_NET_WM_ICON` (keeps property safely under X11 request limit).
pub fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let img = image::load_from_memory(LOGO_PNG_BYTES).ok()?.to_rgba8();
    let resized = if img.width() > 128 || img.height() > 128 {
        image::imageops::resize(&img, 128, 128, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    Some(Arc::new(resized))
}

/// Unified pure-Rust asset source serving our redesigned minimalist FingerBox
/// logo (full-color PNG for GPUI `img()` + SVG vector) plus the full bundled
/// Lucide icon catalog from `gpui-kit-assets`.
pub struct FingerBoxAssets;

impl AssetSource for FingerBoxAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_PNG_PATH {
            return Ok(Some(Cow::Borrowed(LOGO_PNG_BYTES)));
        }
        if path == LOGO_SVG_PATH {
            return Ok(Some(Cow::Borrowed(LOGO_SVG_BYTES)));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit_assets::Assets.list(path)?;
        if path.is_empty() || path == "icons" {
            items.push(SharedString::from(LOGO_PNG_PATH));
            items.push(SharedString::from(LOGO_SVG_PATH));
        }
        Ok(items)
    }
}
