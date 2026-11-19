//! Bounded long-message previews for large chat timelines and bot alerts.
//! Full Mattermost text remains unchanged in Post and is rendered on demand.
//! This module never logs, persists, or transmits message contents.
use std::collections::VecDeque;
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_EXPANDED_POSTS: usize = 48;
const LONG_MESSAGE_BYTES: usize = 1800;
const LONG_MESSAGE_NEWLINES: usize = 16;
const PREVIEW_GRAPHEMES: usize = 700;
const PREVIEW_LINES: usize = 10;

/// Check message size in O(1), or scan at most 1800 bytes to count newlines.
pub fn should_fold(message: &str) -> bool {
    if message.len() > LONG_MESSAGE_BYTES {
        return true;
    }
    message.as_bytes().iter().filter(|&&b| b == b'\n')
        .take(LONG_MESSAGE_NEWLINES).count() >= LONG_MESSAGE_NEWLINES
}

/// Grapheme-safe, bounded plain-text teaser, never fed into Markdown parsing.
/// Slicing Rust bytes or individual Unicode scalar values can split composed
/// emoji such as flags, skin tones and ZWJ sequences; graphemes avoid that.
pub fn preview(message: &str) -> String {
    let mut result = String::with_capacity(1100);
    let mut lines = 1;
    let mut graphemes = 0;
    for cluster in message.graphemes(true) {
        if graphemes >= PREVIEW_GRAPHEMES { break; }
        if cluster == "\n" {
            if lines >= PREVIEW_LINES { break; }
            lines += 1;
        }
        result.push_str(cluster);
        graphemes += 1;
    }
    let clean_len = result.trim_end_matches(char::is_whitespace).len();
    result.truncate(clean_len);
    if result.len() < message.len() { result.push('…'); }
    result
}

/// Stores only a bounded collection of post IDs, never their message texts.
/// Oldest expanded entries are evicted to prevent unbounded RAM use.
#[derive(Debug, Default)]
pub struct ExpandedPosts {
    ids: VecDeque<String>,
}
impl ExpandedPosts {
    pub fn is_expanded(&self, id: &str) -> bool {
        self.ids.iter().any(|item| item == id)
    }
    /// Returns true if post is expanded after the toggle.
    pub fn toggle(&mut self, id: &str) -> bool {
        if id.is_empty() || id.len() > 128 { return false; }
        if let Some(index) = self.ids.iter().position(|item| item == id) {
            self.ids.remove(index);
            return false;
        }
        if self.ids.len() == MAX_EXPANDED_POSTS {
            self.ids.pop_front();
        }
        self.ids.push_back(id.to_owned());
        true
    }
    pub fn clear(&mut self) { self.ids.clear(); }
    #[cfg(test)]
    fn len(&self) -> usize { self.ids.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_or_many_line_messages_are_folded() {
        assert!(!should_fold("Короткое сообщение ✅"));
        assert!(!should_fold(&"x".repeat(LONG_MESSAGE_BYTES)));
        assert!(should_fold(&"x".repeat(LONG_MESSAGE_BYTES + 1)));
        assert!(!should_fold(&"line\n".repeat(LONG_MESSAGE_NEWLINES - 1)));
        assert!(should_fold(&"line\n".repeat(LONG_MESSAGE_NEWLINES)));
    }

    #[test]
    fn preview_has_strict_limits_and_keeps_unicode_graphemes_intact() {
        let source = format!("{}hidden", "👩🏽‍💻".repeat(PREVIEW_GRAPHEMES + 2));
        let p = preview(&source);
        assert!(p.ends_with('…'));
        assert_eq!(p.graphemes(true).count(), PREVIEW_GRAPHEMES + 1);
        assert!(p.starts_with("👩🏽‍💻👩🏽‍💻"));
        assert!(!p.contains("hidden"));
        let with_lines = "first\n".repeat(18);
        let p = preview(&with_lines);
        assert!(p.ends_with('…'));
        assert!(p.lines().count() <= PREVIEW_LINES);
        assert!(!p.contains("first\n".repeat(PREVIEW_LINES + 1).as_str()));
    }

    #[test]
    fn teaser_never_mutates_source_and_marks_truncation() {
        let original = format!("**Markdown** [ссылка](https://example.com)\n{}", "a".repeat(2200));
        let before = original.clone();
        let p = preview(&original);
        assert_eq!(original, before);
        assert!(p.starts_with("**Markdown**"));
        assert!(p.ends_with('…'));
        assert!(p.len() < original.len());
        assert_eq!(preview("plain ✅"), "plain ✅");
    }

    #[test]
    fn expanded_posts_only_keep_bounded_ids_and_support_collapse() {
        let mut state = ExpandedPosts::default();
        assert!(state.toggle("first"));
        assert!(state.is_expanded("first"));
        assert!(!state.toggle("first"));
        assert!(!state.is_expanded("first"));
        assert!(!state.toggle(""));
        assert!(!state.toggle(&"x".repeat(129)));
        for i in 0..MAX_EXPANDED_POSTS + 2 {
            assert!(state.toggle(&format!("post-{i}")));
        }
        assert_eq!(state.len(), MAX_EXPANDED_POSTS);
        assert!(!state.is_expanded("post-0"));
        assert!(!state.is_expanded("post-1"));
        assert!(state.is_expanded("post-2"));
        state.clear();
        assert_eq!(state.len(), 0);
    }
}
