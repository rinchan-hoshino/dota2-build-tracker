//! GPUI image cache for Dota 2 Build Tracker (DBT) embedded offline atlases and brand emblem.
//!
//! Wraps the compiled-in `FPA1` binary atlases (`hero_portraits.bin`, `midway_items.bin`)
//! and `icon.png` as cached `Arc<gpui::Image>` entries so GPUI's GPU image pipeline decodes
//! and uploads each texture lazily on first display with zero disk I/O.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Image, ImageFormat};

use crate::core::atlas::PortraitAtlas;
use crate::platform::{
    EMBEDDED_BRAND_ICON, EMBEDDED_MIDWAY_AUG_ICONS, EMBEDDED_MIDWAY_ITEMS, EMBEDDED_PORTRAIT_ATLAS,
};

/// Immutable shared cache of GPUI-ready embedded images.
pub struct GpuiAssetCache {
    pub brand_icon: Arc<Image>,
    portraits: HashMap<u16, Arc<Image>>,
    items: HashMap<u16, Arc<Image>>,
    aug_icons: HashMap<u16, Arc<Image>>,
}

fn detect_format(bytes: &[u8]) -> ImageFormat {
    if bytes.len() >= 4 && bytes[0] == 0x89 && bytes[1] == 0x50 && bytes[2] == 0x4E && bytes[3] == 0x47 {
        ImageFormat::Png
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        ImageFormat::Jpeg
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ImageFormat::Webp
    } else {
        ImageFormat::Png
    }
}

fn load_fpa1_atlas(raw: &[u8]) -> HashMap<u16, Arc<Image>> {
    let Ok(atlas) = PortraitAtlas::parse(raw) else {
        return HashMap::new();
    };
    let mut map = HashMap::with_capacity(atlas.len());
    for (id, slice) in atlas.entries() {
        let fmt = detect_format(slice);
        map.insert(id, Arc::new(Image::from_bytes(fmt, slice.to_vec())));
    }
    map
}

impl GpuiAssetCache {
    pub fn load_embedded() -> Self {
        let brand_icon = Arc::new(Image::from_bytes(
            ImageFormat::Png,
            EMBEDDED_BRAND_ICON.to_vec(),
        ));
        let portraits = load_fpa1_atlas(EMBEDDED_PORTRAIT_ATLAS);
        let items = load_fpa1_atlas(EMBEDDED_MIDWAY_ITEMS);
        let aug_icons = load_fpa1_atlas(EMBEDDED_MIDWAY_AUG_ICONS);
        Self {
            brand_icon,
            portraits,
            items,
            aug_icons,
        }
    }

    pub fn hero_portrait(&self, hero_id: u16) -> Option<Arc<Image>> {
        self.portraits.get(&hero_id).cloned()
    }

    pub fn item_icon(&self, icon_id: u16) -> Option<Arc<Image>> {
        self.items.get(&icon_id).cloned()
    }

    pub fn aug_icon(&self, icon_id: u16) -> Option<Arc<Image>> {
        self.aug_icons.get(&icon_id).cloned()
    }
}
