use std::ops::Range;
use pulldown_cmark::{Event, Parser, Tag};

/// Expand emoji and bare URLs only in prose. Copy code, link destinations,
/// HTML and all Markdown delimiters byte-for-byte into the viewer input.
pub fn format_prose(source: &str, mut format: impl FnMut(&str) -> String) -> String {
    use pulldown_cmark::{Options, TagEnd};
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut output = String::with_capacity(source.len());
    let mut written = 0;
    let mut pending: Option<Range<usize>> = None;
    let mut protected = 0;
    let flush = |range: Range<usize>, output: &mut String, written: &mut usize,
                 format: &mut dyn FnMut(&str) -> String| {
        output.push_str(&source[*written..range.start]);
        output.push_str(&format(&source[range.clone()]));
        *written = range.end;
    };
    for (event, span) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. }) => protected += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Link | TagEnd::Image) => protected -= 1,
            Event::Text(_) if protected == 0 => {
                if let Some(range) = &mut pending {
                    if span.start <= range.end {
                        range.end = range.end.max(span.end);
                        continue;
                    }
                }
                if let Some(range) = pending.replace(span) {
                    flush(range, &mut output, &mut written, &mut format);
                }
            }
            _ => {}
        }
    }
    if let Some(range) = pending {
        flush(range, &mut output, &mut written, &mut format);
    }
    output.push_str(&source[written..]);
    output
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
    fn prose_transforms_leave_code_and_link_destinations_intact() {
        let text = "**https://site.test** [имя](https://site.test/a_(b)) ``:wave: ``` ``";
        assert_eq!(format_prose(text, crate::linkify::autolink_plain_urls),
            "**<https://site.test>** [имя](https://site.test/a_(b)) ``:wave: ``` ``");
        let text = "``:wave: ` код`` и :wave:";
        assert_eq!(format_prose(text, |s| s.replace(":wave:", "👋")),
            "``:wave: ` код`` и 👋");
    }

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
