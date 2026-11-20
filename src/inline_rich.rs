//! Bounded inline Markdown and color-emoji tokenization.
//! Complex block Markdown stays in CommonMarkViewer as a whole document.
//! No network requests or text logging.
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

const MAX_SOURCE_BYTES: usize = 12 * 1024;
const MAX_LINES: usize = 100;
const MAX_PARTS: usize = 350;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text { content: String, style: InlineStyle },
    Unicode(String),
    Custom { name: String, id: String },
}
fn is_custom_name(candidate: &str) -> bool {
    !candidate.is_empty() && candidate.len() <= 64
        && candidate.bytes().all(|b| b.is_ascii_alphanumeric()
            || matches!(b, b'_' | b'-' | b'+'))
}
fn push_text(parts: &mut Vec<Part>, text: &str, style: InlineStyle) {
    if !text.is_empty() {
        parts.push(Part::Text { content: text.to_owned(), style });
    }
}

/// Split only parser-confirmed text nodes, never Markdown delimiters or code spans.
fn push_tokens(parts: &mut Vec<Part>, text: &str, style: InlineStyle,
    resolved: &HashMap<String, String>, with_images: &mut bool) -> Option<()> {
    let mut plain = 0;
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        let glyph = rest.graphemes(true).next()?;
        let mut len = glyph.len();
        let token = if let Some(tail) = rest.strip_prefix(':') {
            let name = tail.split_once(':').map(|(s, _)| s).filter(|s| is_custom_name(s));
            name.and_then(|name| {
                let token = resolved.get(name).map(|id| Part::Custom {
                    name: name.to_owned(), id: id.clone(),
                }).or_else(|| emojis::get_by_shortcode(name)
                    .map(|e| Part::Unicode(e.as_str().to_owned())));
                if token.is_some() { len = name.len() + 2; }
                token
            })
        } else {
            emojis::get(glyph).map(|_| Part::Unicode(glyph.to_owned()))
        };
        if let Some(token) = token {
            push_text(parts, &text[plain..index], style);
            parts.push(token);
            *with_images = true;
            plain = index + len;
        }
        if parts.len() > MAX_PARTS { return None; }
        index += len;
    }
    push_text(parts, &text[plain..], style);
    Some(())
}

/// Inline layout provides native emoji images. Structured blocks and links
/// are rendered by the full Markdown viewer.
pub fn parse_message(source: &str, resolved: &HashMap<String, String>) -> Option<Vec<Vec<Part>>> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    if source.len() > MAX_SOURCE_BYTES || (source.is_ascii() && !source.contains(':')) {
        return None;
    }
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut lines = Vec::new();
    let mut parts = Vec::new();
    let mut with_images = false;
    let mut depth = [0usize; 3];
    let mut text = String::new();
    let mut paragraph = false;
    for event in Parser::new_ext(source, options) {
        if let Event::Text(value) = event {
            text.push_str(&value);
            continue;
        }
        let style = InlineStyle { bold: depth[0] > 0, italic: depth[1] > 0,
            strike: depth[2] > 0, code: false };
        if !text.is_empty() {
            push_tokens(&mut parts, &text, style, resolved, &mut with_images)?;
            text.clear();
        }
        match event {
            Event::Start(Tag::Paragraph) if !paragraph => paragraph = true,
            Event::End(TagEnd::Paragraph) => {}
            Event::Start(Tag::Strong) => depth[0] += 1,
            Event::End(TagEnd::Strong) => depth[0] -= 1,
            Event::Start(Tag::Emphasis) => depth[1] += 1,
            Event::End(TagEnd::Emphasis) => depth[1] -= 1,
            Event::Start(Tag::Strikethrough) => depth[2] += 1,
            Event::End(TagEnd::Strikethrough) => depth[2] -= 1,
            Event::Code(value) => push_text(&mut parts, &value, InlineStyle { code: true, ..style }),
            Event::SoftBreak | Event::HardBreak => lines.push(std::mem::take(&mut parts)),
            _ => return None,
        }
        if lines.len() >= MAX_LINES || parts.len() > MAX_PARTS { return None; }
    }
    lines.push(parts);
    with_images.then_some(lines)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bold_and_italic_survive_next_to_colored_emoji() {
        let lines = parse_message("**Готово** ✅ *спасибо* :rocket:", &HashMap::new()).unwrap();
        assert!(lines[0].iter().any(|p| matches!(p,
            Part::Text { content, style } if content == "Готово" && style.bold)));
        assert!(lines[0].iter().any(|p| matches!(p,
            Part::Text { content, style } if content == "спасибо" && style.italic)));
        assert!(lines[0].iter().any(|p| matches!(p, Part::Unicode(e) if e == "✅")));
        assert!(lines[0].iter().any(|p| matches!(p, Part::Unicode(e) if e == "🚀")));
    }
    #[test]
    fn custom_and_unicode_emoji_ignore_inline_code() {
        let custom = HashMap::from([("corp".into(), "picture-id".into())]);
        let lines = parse_message("**ОК** :corp: 😀 \x60:corp: ✅\x60", &custom).unwrap();
        assert!(lines[0].iter().any(|p| matches!(p,
            Part::Custom { name, id } if name == "corp" && id == "picture-id")));
        assert!(lines[0].iter().any(|p| matches!(p,
            Part::Text { content, style } if content.contains(":corp: ✅") && style.code)));
    }
    #[test]
    fn complex_markdown_is_not_sliced_or_corrupted() {
        let custom = HashMap::from([("corp".into(), "picture".into())]);
        for input in [
            "\x60\x60\x60rust\nprintln!(\"😀\");\n\x60\x60\x60",
            "| A | B |\n| -- | -- |\n| 😀 | :corp: |",
            "- 😀 first\n- :corp: second",
            "**link** [😀](https://example.org)",
            "> 😀 quoted",
            "    :corp:",
            "# 😀 Heading",
        ] { assert!(parse_message(input, &custom).is_none(), "{input}"); }
    }
    #[test]
    fn gfm_delimiters_and_literal_underscores_survive_next_to_emoji() {
        let lines = parse_message("__жирный__ ***оба*** ~~нет~~ snake_case_id ✅", &HashMap::new()).unwrap();
        let has = |value: &str, b, i, strike| lines[0].iter().any(|p|
            matches!(p, Part::Text { content, style } if content.contains(value)
                && (style.bold, style.italic, style.strike) == (b, i, strike)));
        assert!(has("жирный", true, false, false));
        assert!(has("оба", true, true, false));
        assert!(has("нет", false, false, true));
        assert!(has("snake_case_id", false, false, false));
        let literal = parse_message("unbalanced **bold ✅", &HashMap::new()).unwrap();
        assert!(literal[0].iter().any(|p| matches!(p, Part::Text { content, .. } if content.contains("**bold"))));
    }
    #[test]
    fn bounded_parsing_and_code_only_use_commonmark() {
        assert!(parse_message(&"a".repeat(MAX_SOURCE_BYTES + 1), &HashMap::new()).is_none());
        assert!(parse_message("\x60🚀\x60 only", &HashMap::new()).is_none());
        assert!(parse_message("plain **bold**", &HashMap::new()).is_none());
    }
    #[test]
    fn color_emoji_skin_tones_and_flags_remain_intact() {
        let parts = &parse_message("🎉👍🏽🇫🇮 👩‍💻", &HashMap::new()).unwrap()[0];
        let emoji: Vec<_> = parts.iter().filter_map(|p| match p {
            Part::Unicode(s) => Some(s.as_str()),
            _ => None,
        }).collect();
        assert_eq!(emoji, vec!["🎉", "👍🏽", "🇫🇮", "👩‍💻"]);
    }
}
