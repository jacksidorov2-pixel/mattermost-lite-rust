//! Native chat presentation helpers. Pure functions, no extra server queries.
const GROUP_WINDOW_MS: i64 = 5 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadBadge {
    pub text: String,
    pub mentions: bool,
    pub full_count: i64,
}

fn short_count(count: i64) -> String {
    if count > 99 { "99+".into() } else { count.max(0).to_string() }
}

/// Prefer @mention counts (urgent) over unread message counts. Never let a
/// negative or enormous server-provided counter create an absurdly wide badge.
pub fn unread_badge(unread: i64, mentions: i64) -> Option<UnreadBadge> {
    if mentions > 0 {
        return Some(UnreadBadge {
            text: short_count(mentions), mentions: true,
            full_count: mentions,
        });
    }
    if unread > 0 {
        return Some(UnreadBadge {
            text: short_count(unread), mentions: false,
            full_count: unread,
        });
    }
    None
}

/// Consecutive posts by the same author within 5 minutes show a common
/// header/avatar. Caller explicitly breaks groups at day and system-event
/// boundaries so dates and audit events are never visually merged.
pub fn same_author_group(previous_author: &str, previous_at: i64,
    current_author: &str, current_at: i64, same_day: bool) -> bool {
    same_day && !previous_author.is_empty()
        && previous_at > 0 && current_at > 0
        && previous_author == current_author
        && current_at >= previous_at
        && current_at.saturating_sub(previous_at) <= GROUP_WINDOW_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_only_same_author_and_recent() {
        let previous = 1_000_000;
        assert!(same_author_group("a", previous, "a", previous + 60_000, true));
        assert!(same_author_group("a", previous, "a", previous + GROUP_WINDOW_MS, true));
        assert!(!same_author_group("a", previous, "a", previous + GROUP_WINDOW_MS + 1, true));
        assert!(!same_author_group("a", previous, "b", previous + 1, true));
        assert!(!same_author_group("a", previous, "a", previous - 1, true));
        assert!(!same_author_group("a", previous, "a", previous + 1, false));
        assert!(!same_author_group("", previous, "", previous + 1, true));
        assert!(!same_author_group("a", 0, "a", 0, true));
        assert!(!same_author_group("a", i64::MAX, "a", i64::MIN, true));
    }

    #[test]
    fn unread_counts_are_capped_and_mentions_are_emphasized() {
        assert_eq!(unread_badge(0, 0), None);
        assert_eq!(unread_badge(-42, -1), None);
        assert_eq!(unread_badge(17, 0), Some(UnreadBadge {
            text: "17".into(), mentions: false, full_count: 17,
        }));
        assert_eq!(unread_badge(17, 3), Some(UnreadBadge {
            text: "3".into(), mentions: true, full_count: 3,
        }));
        assert_eq!(unread_badge(15_000, 0).unwrap().text, "99+");
        assert_eq!(unread_badge(15_000, 110).unwrap().text, "99+");
    }
}
