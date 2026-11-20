//! Client-only quick switcher for channels and DMs already visible to this account.
//! No additional server access, raw message text or persistent search history.
use std::collections::{HashMap, HashSet};
use crate::model::{Channel, ChannelMember};

#[derive(Clone, Debug)]
pub struct SwitchResult {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
    pub unread: bool,
    pub favorite: bool,
    score: i32,
    last_post_at: i64,
}

fn match_score(candidate: &str, query: &str) -> Option<i32> {
    if query.is_empty() { return Some(0); }
    let candidate = candidate.to_lowercase();
    if candidate == query { return Some(1_000); }
    if candidate.starts_with(query) { return Some(850); }
    if let Some(position) = candidate.find(query) {
        return Some(if candidate[..position].chars().last()
            .is_none_or(|ch| !ch.is_alphanumeric()) { 720 } else { 600 });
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
    let query = query.trim().trim_start_matches(|ch: char| ch == '#' || ch == '@').trim()
        .to_lowercase().chars().take(120).collect::<String>();
    let mut results = Vec::new();
    for channel in channels {
        if !team_id.is_empty() && channel.team_id != team_id
            && !matches!(channel.kind.as_str(), "D" | "G") {
            continue;
        }
        let title = channel.label(users, my_id);
        let Some(score) = match_score(&title, &query)
            .max(match_score(&channel.name, &query)) else { continue };
        let unread = membership.get(&channel.id).is_some_and(|member|
            member.mention_count > 0 || channel.total_msg_count > member.msg_count);
        let kind = match channel.kind.as_str() {
            "D" => "Личное сообщение",
            "G" => "Групповой диалог",
            "P" => "Приватный канал",
            _ => "Канал",
        };
        results.push(SwitchResult {
            id: channel.id.clone(), title, kind, unread,
            favorite: favorites.contains(&channel.id),
            score, last_post_at: channel.last_post_at,
        });
    }
    // Relevance first, then unread/favorites/recency. No extra server calls.
    results.sort_by(|a, b| b.score.cmp(&a.score)
        .then_with(|| b.unread.cmp(&a.unread))
        .then_with(|| b.favorite.cmp(&a.favorite))
        .then_with(|| b.last_post_at.cmp(&a.last_post_at))
        .then_with(|| a.title.cmp(&b.title)));
    results.truncate(limit.min(30));
    results
}

#[cfg(test)]
mod tests {
    use super::*;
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
