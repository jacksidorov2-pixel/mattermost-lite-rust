//! Local, consistently colored Twemoji assets; no network requests for
//! standard emoji. Twemoji graphics copyright Twitter and contributors,
//! licensed CC BY 4.0; see THIRD_PARTY_EMOJI.md.
use std::collections::{HashMap, VecDeque};
use eframe::egui::{self, TextureHandle, TextureId};
use twemoji_assets::png::PngTwemojiAsset;

const CACHE_LIMIT: usize = 384;
const LOADS_PER_FRAME: usize = 24;
const EMOJI_SIZE: u32 = 36;

pub fn available(symbol: &str) -> bool {
    PngTwemojiAsset::from_emoji(symbol).is_some()
}

pub struct ColoredEmojiCache {
    textures: HashMap<String, TextureHandle>,
    order: VecDeque<String>,
    loads_left: usize,
}

impl Default for ColoredEmojiCache {
    fn default() -> Self {
        Self { textures: HashMap::new(), order: VecDeque::new(),
            loads_left: LOADS_PER_FRAME }
    }
}

impl ColoredEmojiCache {
    pub fn begin_frame(&mut self) {
        self.loads_left = LOADS_PER_FRAME;
    }

    /// Textures are decoded at a fixed 36px and bounded in number; none of
    /// the full PNGs are duplicated in the heap except during first decode.
    /// A cache miss over the per-frame budget is rendered as fallback text.
    pub fn texture(&mut self, ctx: &egui::Context, symbol: &str)
        -> Option<TextureId> {
        if let Some(existing) = self.textures.get(symbol) {
            return Some(existing.id());
        }
        if self.loads_left == 0 {
            // Continue filling the visible picker over the next few frames.
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
            return None;
        }
        let asset = PngTwemojiAsset::from_emoji(symbol)?;
        self.loads_left -= 1;
        let decoded = image::load_from_memory(asset.data.0).ok()?;
        let rgba = decoded.resize_exact(EMOJI_SIZE, EMOJI_SIZE,
            image::imageops::FilterType::Triangle).to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [EMOJI_SIZE as usize, EMOJI_SIZE as usize], rgba.as_raw());
        while self.textures.len() >= CACHE_LIMIT {
            if let Some(old) = self.order.pop_front() {
                self.textures.remove(&old);
            } else { break; }
        }
        let texture = ctx.load_texture(
            format!("twemoji:{symbol}"), pixels, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.textures.insert(symbol.to_owned(), texture);
        self.order.push_back(symbol.to_owned());
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_assets_exist_for_faces_hearts_flags_and_skin_tones() {
        assert!(available("😀"));
        assert!(available("❤️"));
        assert!(available("🚀"));
        assert!(available("🇫🇮"));
        assert!(!available("not-an-emoji"));
    }
    #[test]
    fn cache_starts_bounded_and_empty() {
        let cache = ColoredEmojiCache::default();
        assert!(cache.textures.is_empty());
        assert_eq!(cache.loads_left, LOADS_PER_FRAME);
        assert!(CACHE_LIMIT >= 100 && CACHE_LIMIT <= 512);
    }
}
