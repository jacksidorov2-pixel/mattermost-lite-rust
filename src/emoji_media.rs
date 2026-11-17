//! Small bounded helpers for emoji thumbnails and Markdown shortcodes.
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use image::{AnimationDecoder, ImageDecoder};

pub const GIF_FRAME_LIMIT: usize = 24;
pub const GIF_DIMENSION_LIMIT: u32 = 512;

pub struct GifPreviewFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub delay_ms: u64,
}

/// Decode only the first 24 small composited GIF frames on the asset worker.
/// The UI receives scaled RGBA, never unbounded compressed animation data.
pub fn gif_preview(bytes: &[u8]) -> Option<Vec<GifPreviewFrame>> {
    if bytes.len() > 2 * 1024 * 1024
        || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > GIF_DIMENSION_LIMIT
        || height > GIF_DIMENSION_LIMIT {
        return None;
    }
    let mut result = Vec::new();
    for frame in decoder.into_frames().take(GIF_FRAME_LIMIT) {
        let frame = frame.ok()?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let delay_ms = (numer as u64 / (denom as u64).max(1)).clamp(80, 1000);
        let scaled = image::DynamicImage::ImageRgba8(frame.into_buffer())
            .thumbnail(48, 48).to_rgba8();
        result.push(GifPreviewFrame {
            width: scaled.width() as usize,
            height: scaled.height() as usize,
            rgba: scaled.into_raw(),
            delay_ms,
        });
    }
    if result.len() < 2 { None } else { Some(result) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Emoji { name: String, id: String },
}

/// Find unknown custom shortcodes in ordinary Markdown, not in code spans/fences.
pub fn shortcode_candidates(message: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut dedup = HashSet::new();
    let mut fenced = false;
    for line in message.lines().take(140) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced { continue; }
        let mut in_code = false;
        let mut rest = line;
        while !rest.is_empty() {
            if rest.starts_with('`') {
                in_code = !in_code;
                rest = &rest[1..];
                continue;
            }
            if !in_code && rest.starts_with(':') {
                if let Some(end) = rest[1..].find(':') {
                    let name = &rest[1..end + 1];
                    if valid_name(name) && emojis::get_by_shortcode(name).is_none() {
                        if dedup.insert(name.to_owned()) {
                            found.push(name.to_owned());
                        }
                        rest = &rest[end + 2..];
                        continue;
                    }
                }
            }
            let c = rest.chars().next().unwrap_or_default();
            rest = &rest[c.len_utf8()..];
        }
    }
    found.truncate(12);
    found
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+')
    })
}

/// Split a paragraph into plain text and already-resolved emoji IDs.
pub fn inline_segments(line: &str, resolved: &HashMap<String, String>) -> Vec<Segment> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_code = false;
    let mut rest = line;
    while !rest.is_empty() {
        if rest.starts_with('`') {
            in_code = !in_code;
            current.push('`');
            rest = &rest[1..];
            continue;
        }
        if !in_code && rest.starts_with(':') {
            if let Some(end) = rest[1..].find(':') {
                let name = &rest[1..end + 1];
                if valid_name(name) {
                    if let Some(id) = resolved.get(name) {
                        if !current.is_empty() {
                            parts.push(Segment::Text(std::mem::take(&mut current)));
                        }
                        parts.push(Segment::Emoji { name: name.to_owned(), id: id.clone() });
                        rest = &rest[end + 2..];
                        continue;
                    }
                }
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        current.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !current.is_empty() {
        parts.push(Segment::Text(current));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scans_custom_emoji_but_skips_code_and_standard() {
        let input = "Привет :custom_ok: :thumbsup: `:code:`\n```\n:hidden:\n```\n:another+emoji: :custom_ok:";
        assert_eq!(shortcode_candidates(input), vec!["custom_ok", "another+emoji"]);
    }
    #[test]
    fn splits_only_resolved_custom_emoji() {
        let mut map = HashMap::new();
        map.insert("made_up".into(), "abc".into());
        assert_eq!(inline_segments("Привет :made_up: и :unknown:", &map), vec![
            Segment::Text("Привет ".into()),
            Segment::Emoji { name: "made_up".into(), id: "abc".into() },
            Segment::Text(" и :unknown:".into()),
        ]);
        assert_eq!(inline_segments("`:made_up:`", &map),
            vec![Segment::Text("`:made_up:`".into())]);
    }
    #[test]
    fn malformed_gif_is_safe() {
        assert!(gif_preview(b"GIF89ahello").is_none());
        assert!(gif_preview(b"not a gif").is_none());
    }
}
