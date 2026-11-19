//! Channel-wide mentions in ordinary Mattermost posts.
//! Suggestions never notify users; sending always requires an explicit approval.
//! This intentionally errs on the side of warning for mentions in Markdown code.
const ALL: [(&str, &str); 3] = [
    ("channel", "Все участники канала"),
    ("here", "Участники канала в сети"),
    ("all", "Все участники канала (синоним @channel)"),
];

/// Special mentions are intentionally not suggested in direct/group DMs.
pub fn suggestions(prefix: &str, is_channel: bool) -> Vec<(&'static str, &'static str)> {
    if !is_channel || prefix.len() > 32 || !prefix.is_ascii() {
        return Vec::new();
    }
    let prefix = prefix.to_ascii_lowercase();
    ALL.into_iter().filter(|(trigger, _)| trigger.starts_with(&prefix)).collect()
}

fn mention_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.')
}

/// Find only standalone @channel/@all/@here mentions; not email addresses,
/// @channel_etc or @heretic. Caller must also check server channel kind.
pub fn find_broadcasts(text: &str) -> Vec<&'static str> {
    let mut matches = Vec::new();
    for (mention, _) in ALL {
        let needle = format!("@{mention}");
        if text.match_indices(&needle).any(|(start, _)| {
            let before = text[..start].chars().next_back();
            let after = text[start + needle.len()..].chars().next();
            !before.is_some_and(mention_word_char)
                && !after.is_some_and(mention_word_char)
        }) {
            matches.push(mention);
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suggestions_have_channel_scoping_and_match_prefix() {
        assert_eq!(suggestions("", true).len(), 3);
        assert_eq!(suggestions("CH", true)[0].0, "channel");
        assert_eq!(suggestions("he", true)[0].0, "here");
        assert!(suggestions("x", true).is_empty());
        assert!(suggestions("", false).is_empty());
    }

    #[test]
    fn standalone_broadcast_mentions_are_detected() {
        assert_eq!(find_broadcasts("Важно для @channel, и @here!"), vec!["channel", "here"]);
        assert_eq!(find_broadcasts("@all\nпроверьте"), vec!["all"]);
        assert_eq!(find_broadcasts("text @here text"), vec!["here"]);
    }

    #[test]
    fn email_and_longer_usernames_are_not_broadcasts() {
        assert!(find_broadcasts("a@here.com").is_empty());
        assert!(find_broadcasts("foo@channel test").is_empty());
        assert!(find_broadcasts("@here123 @channel_name @all-team").is_empty());
        assert!(find_broadcasts("someone@all.ru").is_empty());
    }

    #[test]
    fn repeated_mentions_prompt_once_per_trigger() {
        assert_eq!(find_broadcasts("@here @here @here"), vec!["here"]);
    }
}
