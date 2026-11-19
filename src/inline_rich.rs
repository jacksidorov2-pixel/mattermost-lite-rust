//! Bounded inline Markdown and color-emoji tokenization.
//! Complex block Markdown stays in CommonMarkViewer as a whole document.
//! No network requests or text logging.
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

const MAX_SOURCE_BYTES: usize = 12 * 1024;
const MAX_LINES: usize = 100;
const MAX_PARTS: usize = 350;
const TICK: char = '\x60';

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
fn complicated_markdown_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    // Keep block markup intact. Never manually split a table, heading,
    // list, link, quote, image, escaped text, or indented code.
    let nested_code = line.len() - trimmed.len() >= 4;
    nested_code
        || (trimmed.starts_with('#') && trimmed.trim_start_matches('#').starts_with(' '))
        || trimmed.starts_with('>')
        || trimmed.starts_with("- ") || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed.starts_with("---")
        || trimmed.starts_with("~~~") || trimmed.starts_with("\x60\x60\x60")
        || trimmed.starts_with("1. ") || trimmed.starts_with("1) ")
        || line.contains("http://") || line.contains("https://")
        || line.contains(&['[', ']', '|', '<', '>', '\\', '\t'][..])
        || line.ends_with("  ")
}
fn push_text(parts: &mut Vec<Part>, buffer: &mut String, style: InlineStyle) {
    if !buffer.is_empty() {
        parts.push(Part::Text { content: std::mem::take(buffer), style });
    }
}
fn parse_line(line: &str, resolved: &HashMap<String, String>)
    -> Option<(Vec<Part>, bool)> {
    if complicated_markdown_line(line) { return None; }
    let mut parts = Vec::new();
    let mut plain = String::new();
    let mut style = InlineStyle::default();
    let mut has_images = false;
    let mut rest = line;
    while !rest.is_empty() {
        if parts.len() >= MAX_PARTS { return None; }
        // Paired delimiters only; unmatched markers remain literal. Inline
        // code takes priority over all emoji parsing.
        if rest.starts_with(TICK) {
            let suffix = &rest[1..];
            if style.code || suffix.contains(TICK) {
                push_text(&mut parts, &mut plain, style);
                style.code = !style.code;
                rest = suffix;
                continue;
            }
        }
        if !style.code {
            let mut handled = false;
            for marker in ["**", "~~", "*", "_"] {
                if !rest.starts_with(marker) { continue; }
                let currently_open = match marker {
                    "**" => style.bold, "~~" => style.strike,
                    _ => style.italic,
                };
                // An opening delimiter with no closing partner is ambiguous:
                // delegate the entire post to CommonMark instead of silently
                // discarding a marker in a mixed text/emoji message.
                if !currently_open && !rest[marker.len()..].contains(marker) {
                    return None;
                }
                if currently_open || rest[marker.len()..].contains(marker) {
                    push_text(&mut parts, &mut plain, style);
                    match marker {
                        "**" => style.bold = !style.bold,
                        "~~" => style.strike = !style.strike,
                        _ => style.italic = !style.italic,
                    }
                    rest = &rest[marker.len()..];
                    handled = true;
                    break;
                }
            }
            if handled { continue; }
            if let Some(after) = rest.strip_prefix(':') {
                if let Some(end) = after.find(':') {
                    let name = &after[..end];
                    if is_custom_name(name) {
                        if let Some(id) = resolved.get(name) {
                            push_text(&mut parts, &mut plain, style);
                            parts.push(Part::Custom {
                                name: name.to_owned(), id: id.clone(),
                            });
                            rest = &after[end + 1..];
                            has_images = true;
                            continue;
                        }
                        if let Some(emoji) = emojis::get_by_shortcode(name) {
                            push_text(&mut parts, &mut plain, style);
                            parts.push(Part::Unicode(emoji.as_str().to_owned()));
                            rest = &after[end + 1..];
                            has_images = true;
                            continue;
                        }
                    }
                }
            }
        }
        let grapheme = rest.graphemes(true).next().unwrap_or_default();
        if grapheme.is_empty() { break; }
        if !style.code && emojis::get(grapheme).is_some() {
            push_text(&mut parts, &mut plain, style);
            parts.push(Part::Unicode(grapheme.to_owned()));
            has_images = true;
        } else {
            plain.push_str(grapheme);
        }
        rest = &rest[grapheme.len()..];
    }
    if style.code || style.bold || style.italic || style.strike {
        return None;
    }
    push_text(&mut parts, &mut plain, style);
    Some((parts, has_images))
}
/// Render only unambiguous simple inline syntax, and only if an image token
/// is present. Otherwise use CommonMark on the entire original message.
pub fn parse_message(source: &str, resolved: &HashMap<String, String>)
    -> Option<Vec<Vec<Part>>> {
    if source.len() > MAX_SOURCE_BYTES { return None; }
    let mut rendered = Vec::new();
    let mut with_images = false;
    for line in source.split('\n') {
        if rendered.len() >= MAX_LINES { return None; }
        let (parts, has_images) = parse_line(line, resolved)?;
        with_images |= has_images;
        rendered.push(parts);
    }
    if with_images { Some(rendered) } else { None }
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
            "unbalanced **bold ✅",
        ] { assert!(parse_message(input, &custom).is_none(), "{input}"); }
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
