//! Client-only quick switcher for channels and DMs already visible to this account.
//! No additional server access, raw message text or persistent search history.
use std::collections::{HashMap, HashSet};
use crate::model::{Channel, ChannelMember};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwitchScope { All, Conversations, Channels }

fn scoped_query(raw: &str) -> (SwitchScope, String) {
    let raw = raw.trim();
    let (scope, query) = if let Some(query) = raw.strip_prefix('@') {
        (SwitchScope::Conversations, query)
    } else if let Some(query) = raw.strip_prefix('#') {
        (SwitchScope::Channels, query)
    } else {
        (SwitchScope::All, raw)
    };
    (scope, query.trim().to_lowercase().chars().take(120).collect())
}

#[derive(Clone, Debug)]
pub struct SwitchResult {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
    pub unread: bool,
    pub favorite: bool,
    pub mentions: i64,
    pub last_viewed_at: i64,
    score: i32,
    last_post_at: i64,
}

pub fn threads_match(query: &str) -> bool {
    let term = query.trim().to_lowercase();
    !term.is_empty() && ["отслеживаемые обсуждения", "треды", "threads"]
        .iter().any(|name| name.starts_with(&term) || name.split_whitespace().any(|word| word.starts_with(&term)))
}

fn match_score(candidate: &str, query: &str) -> Option<i32> {
    if query.is_empty() { return Some(0); }
    let candidate = candidate.trim_start_matches(['#', '@']).trim_start().to_lowercase();
    if candidate == query { return Some(1_000); }
    if candidate.starts_with(query) { return Some(850); }
    if let Some(position) = candidate.find(query) {
        return Some(if candidate[..position].chars().last()
            .is_none_or(|ch| !ch.is_alphanumeric()) { 720 } else { 600 });
    }
    let mut terms = query.split(|ch: char| ch.is_whitespace() || ch == ',').filter(|s| !s.is_empty());
    if let (Some(first), Some(second)) = (terms.next(), terms.next()) {
        return (candidate.contains(first) && candidate.contains(second)
            && terms.all(|term| candidate.contains(term))).then_some(500);
    }
    // Subsequence matching helps with abbreviations such as "secops".
    let mut remaining = candidate.chars();
    query.chars().all(|needle| remaining.any(|letter| letter == needle))
        .then_some(220)
}

pub fn search(channels: &[Channel], users: &HashMap<String, String>,
    my_id: &str, team_id: &str, query: &str,
    favorites: &HashSet<String>, membership: &HashMap<String, ChannelMember>,
    limit: usize) -> Vec<SwitchResult> {
    // Match the official quick-switch mental model: @ limits to DMs/group DMs,
    // # limits to channels. Unprefixed queries search both without extra API calls.
    let (scope, query) = scoped_query(query);
    let mut results = Vec::new();
    for channel in channels {
        match scope {
            SwitchScope::Conversations if !matches!(channel.kind.as_str(), "D" | "G") => continue,
            SwitchScope::Channels if !matches!(channel.kind.as_str(), "O" | "P") => continue,
            _ => {}
        }
        if !team_id.is_empty() && channel.team_id != team_id
            && !matches!(channel.kind.as_str(), "D" | "G") {
            continue;
        }
        let title = channel.label(users, my_id);
        let Some(score) = match_score(&title, &query)
            .max(match_score(&channel.name, &query)) else { continue };
        let member = membership.get(&channel.id);
        let mentions = member.map_or(0, |m| m.mention_count.max(0));
        let unread = member.is_some_and(|m| mentions > 0 ||
            (channel.total_msg_count > m.msg_count &&
             !m.notify_props.get("mark_unread").is_some_and(|mode| mode == "mention")));
        let last_viewed_at = member.map_or(0, |m| m.last_viewed_at);
        let kind = match channel.kind.as_str() {
            "D" => "Личное сообщение",
            "G" => "Групповой диалог",
            "P" => "Приватный канал",
            _ => "Канал",
        };
        results.push(SwitchResult {
            id: channel.id.clone(), title, kind, unread, mentions, last_viewed_at,
            favorite: favorites.contains(&channel.id),
            score, last_post_at: channel.last_post_at,
        });
    }
    // Relevance first, then unread/favorites/recency. No extra server calls.
    results.sort_by(|a, b| b.score.cmp(&a.score)
        .then_with(|| b.unread.cmp(&a.unread))
        .then_with(|| b.last_viewed_at.cmp(&a.last_viewed_at))
        .then_with(|| b.favorite.cmp(&a.favorite))
        .then_with(|| b.last_post_at.cmp(&a.last_post_at))
        .then_with(|| a.title.cmp(&b.title)));
    results.truncate(limit.min(30));
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threads_are_searchable_without_shadowing_channel_filters() {
        for query in [" Обсуж ", "Тре", "threads"] { assert!(threads_match(query)); }
        for query in ["", "@threads", "#обсуждения", "security"] { assert!(!threads_match(query)); }
    }

    fn channel(id: &str, title: &str, kind: &str, team: &str) -> Channel {
        Channel {
            id: id.into(), name: title.into(), display_name: title.into(),
            team_id: team.into(), total_msg_count: 0, last_post_at: 100,
            header: String::new(), purpose: String::new(), kind: kind.into(),
        }
    }

    #[test]
    fn matches_username_channel_and_abbreviations_without_cross_team_leakage() {
        let channels = vec![
            channel("security", "security-operations", "O", "current"),
            channel("archive", "archive", "O", "other"),
            channel("dm", "me__alice", "D", ""),
        ];
        let users = HashMap::from([("alice".into(), "Алиса".into())]);
        let favorite = HashSet::new();
        let membership = HashMap::new();
        let lookup = |query| search(&channels, &users, "me", "current", query,
            &favorite, &membership, 12);
        assert_eq!(lookup("SECOPS")[0].id, "security");
        assert_eq!(lookup("@алиса")[0].id, "dm");
        assert!(lookup("archive").is_empty());
        assert!(lookup("xyz").is_empty());
    }

    #[test]
    fn switcher_matches_reordered_group_members_and_ranks_recent_visits() {
        assert!(match_score("# Алиса, Борис", "борис алиса").is_some());
        assert!(match_score("# Алиса, Борис", "борис иван").is_none());
        let mut channels = vec![channel("recent", "recent", "O", "t"),
            channel("active", "active", "O", "t")];
        channels[1].last_post_at = 999;
        channels[1].total_msg_count = 42;
        let member = |id: &str, viewed| ChannelMember {
            channel_id: id.into(), user_id: "me".into(), msg_count: 0, mention_count: 0,
            last_viewed_at: viewed, notify_props: HashMap::from([("mark_unread".into(), "mention".into())]),
        };
        let members = HashMap::from([("recent".into(), member("recent", 2)),
            ("active".into(), member("active", 1))]);
        let result = search(&channels, &HashMap::new(), "me", "t", "", &HashSet::new(), &members, 12);
        assert_eq!(result[0].id, "recent");
        assert!(!result[1].unread);
    }

    #[test]
    fn typed_prefixes_keep_channels_and_conversations_separate() {
        let channels = vec![
            channel("alice-channel", "alice", "O", "current"),
            channel("alice-private", "alice-private", "P", "current"),
            channel("alice-dm", "me__alice", "D", ""),
            channel("group", "project-alice", "G", ""),
            channel("other-team", "archive", "O", "other"),
        ];
        let users = HashMap::from([("alice".into(), "Алиса".into())]);
        let favorites = HashSet::new();
        let members = HashMap::new();
        let lookup = |query| search(&channels, &users, "me", "current", query,
            &favorites, &members, 20);

        let channels_only = lookup(" #alice ");
        assert_eq!(channels_only.len(), 2);
        assert!(channels_only.iter().all(|result|
            matches!(result.kind, "Канал" | "Приватный канал")));
        let conversations_only = lookup("@alice");
        assert_eq!(conversations_only.len(), 2);
        assert!(conversations_only.iter().all(|result|
            matches!(result.kind, "Личное сообщение" | "Групповой диалог")));
        assert_eq!(lookup("@").len(), 2);
        assert_eq!(lookup("#").len(), 2);
        assert!(lookup("#archive").is_empty());
        assert_eq!(scoped_query(" @ АЛИСА "),
            (SwitchScope::Conversations, "алиса".to_owned()));
        assert_eq!(lookup("alice").len(), 4);
    }

    #[test]
    fn ranks_unread_then_favorite_and_limits_results() {
        let mut channels = vec![
            channel("a", "project-alpha", "O", "current"),
            channel("b", "project-beta", "O", "current"),
            channel("c", "project-gamma", "O", "current"),
        ];
        channels[0].total_msg_count = 4;
        channels[1].total_msg_count = 4;
        let favorite = HashSet::from(["a".to_owned()]);
        let membership = HashMap::from([("b".to_owned(), ChannelMember {
            channel_id: "b".into(), user_id: "me".into(),
            notify_props: HashMap::new(), msg_count: 1, mention_count: 0,
            last_viewed_at: 0,
        })]);
        let result = search(&channels, &HashMap::new(), "me", "current", "project",
            &favorite, &membership, 2);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].id, "b");
        assert_eq!(result[1].id, "a");
    }
}
