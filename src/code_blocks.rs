use std::ops::Range;
use pulldown_cmark::{Event, Parser, Tag};

/// Keep literal Markdown code blocks intact during emoji and URL expansion.
pub fn format_prose(source: &str, mut format: impl FnMut(&str) -> String) -> String {
    if !source.contains("```") && !source.contains("~~~") {
        return format(source);
    }
    let mut result = String::with_capacity(source.len());
    let mut end = 0;
    for (event, span) in Parser::new(source).into_offset_iter() {
        if matches!(event, Event::Start(Tag::CodeBlock(_))) {
            if end < span.start {
                result.push_str(&format(&source[end..span.start]));
            }
            result.push_str(&source[span.clone()]);
            end = span.end;
        }
    }
    result.push_str(&format(&source[end..]));
    result
}

/// egui stores caret positions in Unicode scalar values.
pub fn insert(draft: &mut String, selection: Option<Range<usize>>) -> Range<usize> {
    let length = draft.chars().count();
    let range = selection.filter(|r| r.start <= r.end && r.end <= length)
        .unwrap_or(length..length);
    let byte = |n| draft.char_indices().nth(n).map_or(draft.len(), |(i, _)| i);
    let bytes = byte(range.start)..byte(range.end);
    let selected = &draft[bytes.clone()];
    let longest = selected.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    let before = if bytes.start > 0 && !draft[..bytes.start].ends_with('\n') { "\n" } else { "" };
    let after = if bytes.end < draft.len() && !draft[bytes.end..].starts_with('\n') { "\n" } else { "" };
    let newline = if selected.ends_with('\n') { "" } else { "\n" };
    let block = format!("{before}{fence}\n{selected}{newline}{fence}{after}");
    let start = range.start + before.len() + fence.len() + 1;
    draft.replace_range(bytes, &block);
    start..start + (range.end - range.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_block_accepts_typing_at_caret() {
        let mut draft = String::from("до🚀после");
        assert_eq!(insert(&mut draft, Some(3..3)), 8..8);
        assert_eq!(draft, "до🚀\n```\n\n```\nпосле");
    }

    #[test]
    fn selection_preserves_code_and_prose() {
        let body = "  🚀\n```\n:wave: https://example.org\n";
        let mut draft = format!("текст\n{body}конец");
        let len = body.chars().count();
        let selection = insert(&mut draft, Some(6..6 + len));
        assert_eq!(draft.chars().skip(selection.start).take(len).collect::<String>(), body);
        assert_eq!(format_prose(&draft, str::to_uppercase),
            format!("ТЕКСТ\n````\n{body}````\nКОНЕЦ"));
    }
}
