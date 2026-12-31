use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub const LOGO_SVG_PATH: &str = "icons/fingerbox-logo.svg";
const LOGO_SVG_BYTES: &[u8] = include_bytes!("../../../build/logo.svg");

/// Unified pure-Rust asset source serving our redesigned minimalist FingerBox
/// vector logo plus the full bundled Lucide icon catalog from `gpui-kit-assets`.
pub struct FingerBoxAssets;

impl AssetSource for FingerBoxAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_SVG_PATH {
            return Ok(Some(Cow::Borrowed(LOGO_SVG_BYTES)));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit_assets::Assets.list(path)?;
        if path.is_empty() || path == "icons" {
            items.push(SharedString::from(LOGO_SVG_PATH));
        }
        Ok(items)
    }
}
