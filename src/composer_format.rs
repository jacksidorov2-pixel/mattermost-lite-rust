//! Cursor-aware Markdown formatting using Unicode character offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatKind { Bold, Italic, Strike, Code, List, Quote, Link }

fn byte_at(s: &str, index: usize) -> usize {
    s.char_indices().nth(index).map(|(i, _)| i).unwrap_or(s.len())
}

pub fn apply(text: &mut String, a: usize, b: usize, kind: FormatKind) -> (usize, usize) {
    let len = text.chars().count();
    let start = a.min(b).min(len);
    let end = a.max(b).min(len);
    let from = byte_at(text, start);
    let to = byte_at(text, end);
    let delimiter = match kind {
        FormatKind::Bold => Some("**"),
        FormatKind::Italic => Some("*"),
        FormatKind::Strike => Some("~~"),
        FormatKind::Code => Some("\u{60}"),
        _ => None,
    };
    if let Some(marker) = delimiter {
        let count = marker.chars().count();
        if start == end {
            text.insert_str(from, &format!("{marker}{marker}"));
            return (start + count, start + count);
        }
        let wrapped = start >= count && end + count <= len
            && text.get(byte_at(text, start - count)..from) == Some(marker)
            && text.get(to..byte_at(text, end + count)) == Some(marker);
        if wrapped {
            text.replace_range(to..byte_at(text, end + count), "");
            text.replace_range(byte_at(text, start - count)..from, "");
            return (start - count, end - count);
        }
        text.insert_str(to, marker);
        text.insert_str(from, marker);
        return (start + count, end + count);
    }
    let selected = text[from..to].to_owned();
    match kind {
        FormatKind::Link => {
            if selected.is_empty() {
                text.insert_str(from, "[название](https://)");
                (start + 1, start + 9)
            } else {
                text.replace_range(from..to, &format!("[{selected}](https://)"));
                let url_start = start + selected.chars().count() + 3;
                (url_start, url_start + 8)
            }
        }
        FormatKind::List | FormatKind::Quote => {
            let prefix = if kind == FormatKind::List { "- " } else { "> " };
            if selected.is_empty() {
                let before = text[..from].rsplit('\n').next().unwrap_or("");
                let addition = if before.trim().is_empty() {
                    prefix.to_owned()
                } else { format!("\n{prefix}") };
                text.insert_str(from, &addition);
                let caret = start + addition.chars().count();
                (caret, caret)
            } else {
                let replacement = selected.lines()
                    .map(|line| format!("{prefix}{line}"))
                    .collect::<Vec<_>>().join("\n");
                text.replace_range(from..to, &replacement);
                let caret = start + replacement.chars().count();
                (caret, caret)
            }
        }
        _ => (start, end),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_selection_can_be_wrapped_and_unwrapped() {
        let mut s = "Привет мир".to_owned();
        assert_eq!(apply(&mut s, 7, 10, FormatKind::Bold), (9,12));
        assert_eq!(s, "Привет **мир**");
        assert_eq!(apply(&mut s, 9, 12, FormatKind::Bold), (7,10));
        assert_eq!(s, "Привет мир");
    }
    #[test]
    fn empty_selection_uses_caret_instead_of_appending_to_end() {
        let mut s = "abc def".to_owned();
        assert_eq!(apply(&mut s, 4, 4, FormatKind::Italic), (5,5));
        assert_eq!(s, "abc **def");
        let mut s = "😊".to_owned();
        assert_eq!(apply(&mut s, 70, 70, FormatKind::Code), (2,2));
        assert_eq!(s.chars().count(), 3);
    }
    #[test]
    fn links_have_editable_selection() {
        let mut s = "тест".to_owned();
        assert_eq!(apply(&mut s, 0, 4, FormatKind::Link), (7,15));
        assert_eq!(s, "[тест](https://)");
        let mut s = String::new();
        assert_eq!(apply(&mut s, 0, 0, FormatKind::Link), (1,9));
    }
    #[test]
    fn lists_and_quotes_work_with_multiple_lines() {
        let mut s = "первый\nвторой".to_owned();
        let end = s.chars().count();
        assert_eq!(apply(&mut s, 0, end, FormatKind::List), (17,17));
        assert_eq!(s, "- первый\n- второй");
        let mut s = "abc".to_owned();
        assert_eq!(apply(&mut s, 3, 3, FormatKind::Quote), (6,6));
        assert_eq!(s, "abc\n> ");
    }
}
