//! Small, bounded snapshots of participants in server-provided post metadata.
//! No global directory enumeration or asynchronous profile calls on rendering.
use std::collections::HashSet;
use crate::model::Post;

pub const MAX_VISIBLE_PEOPLE_ROWS: usize = 80;
pub const MAX_PEOPLE_LOOKUP: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeopleKind {
    Acknowledgements,
    Reactions,
}

impl PeopleKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Acknowledgements => "Кто подтвердил ознакомление",
            Self::Reactions => "Кто поставил реакции",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRow {
    pub user_id: String,
    pub emoji_name: String,
    pub at: i64,
}

#[derive(Clone, Debug)]
pub struct PeopleSnapshot {
    pub post_id: String,
    pub kind: PeopleKind,
    pub rows: Vec<PersonRow>,
    /// Total unique, valid entries in metadata, not a server-side global count.
    pub total: usize,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn from_post(post: &Post, kind: PeopleKind) -> PeopleSnapshot {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0;
    let mut add = |user_id: &str, emoji_name: &str, at: i64| {
        if !valid_id(user_id) || emoji_name.len() > 64 { return; }
        // A reaction is one emoji per user; acknowledgement is one per user.
        if !seen.insert((user_id.to_owned(), emoji_name.to_owned())) { return; }
        total += 1;
        if rows.len() < MAX_VISIBLE_PEOPLE_ROWS {
            rows.push(PersonRow {
                user_id: user_id.to_owned(),
                emoji_name: emoji_name.to_owned(), at,
            });
        }
    };
    match kind {
        PeopleKind::Acknowledgements => {
            if let Some(priority) = &post.metadata.priority {
                for ack in &priority.acknowledgements {
                    add(&ack.user_id, "", ack.acknowledged_at);
                }
            }
        }
        PeopleKind::Reactions => {
            for reaction in &post.metadata.reactions {
                if reaction.emoji_name.is_empty() { continue; }
                add(&reaction.user_id, &reaction.emoji_name, 0);
            }
        }
    }
    PeopleSnapshot { post_id: post.id.clone(), kind, rows, total }
}

impl PeopleSnapshot {
    /// Only batch names for entries currently displayed. Do not issue more
    /// than one bounded lookup of users whose IDs were seen in this post.
    pub fn visible_user_ids(&self) -> Vec<String> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        for row in &self.rows {
            if seen.insert(&row.user_id) {
                result.push(row.user_id.clone());
                if result.len() == MAX_PEOPLE_LOOKUP { break; }
            }
        }
        result
    }

    pub fn has_unresolved_rows(&self) -> bool {
        self.rows.iter().any(|row| !self.visible_user_ids().contains(&row.user_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Post;
    fn post(raw: &str) -> Post { serde_json::from_str(raw).unwrap() }

    #[test]
    fn unique_acknowledgements_ignore_invalid_ids() {
        let post = post(r#"{"id":"p","user_id":"author","metadata":{"priority":{
            "priority":"important","requested_ack":true,
            "acknowledgements":[
                {"user_id":"abc","acknowledged_at":123},
                {"user_id":"abc","acknowledged_at":123},
                {"user_id":"bad/slash","acknowledged_at":333},
                {"user_id":"def","acknowledged_at":456}
            ]}}}"#);
        let snapshot = from_post(&post, PeopleKind::Acknowledgements);
        assert_eq!(snapshot.total, 2);
        assert_eq!(snapshot.rows[1].at, 456);
        assert_eq!(snapshot.visible_user_ids(), vec!["abc", "def"]);
    }

    #[test]
    fn reactions_are_separated_by_emoji_and_deduplicated() {
        let post = post(r#"{"id":"p","user_id":"author","metadata":{"reactions":[
            {"user_id":"abc","emoji_name":"thumbsup"},
            {"user_id":"abc","emoji_name":"thumbsup"},
            {"user_id":"abc","emoji_name":"heart"},
            {"user_id":"def","emoji_name":"heart"}
        ]}}"#);
        let snapshot = from_post(&post, PeopleKind::Reactions);
        assert_eq!(snapshot.total, 3);
        assert_eq!(snapshot.visible_user_ids(), vec!["abc", "def"]);
        assert_eq!(snapshot.rows[1].emoji_name, "heart");
    }

    #[test]
    fn bounds_rows_and_batched_profile_requests() {
        let reactions: Vec<_> = (0..250).map(|i| serde_json::json!({
            "user_id": format!("u{i}"), "emoji_name": "wave"
        })).collect();
        let post: Post = serde_json::from_value(serde_json::json!({
            "id":"p", "user_id":"author", "metadata":{"reactions":reactions}
        })).unwrap();
        let snapshot = from_post(&post, PeopleKind::Reactions);
        assert_eq!(snapshot.total, 250);
        assert_eq!(snapshot.rows.len(), MAX_VISIBLE_PEOPLE_ROWS);
        assert_eq!(snapshot.visible_user_ids().len(), MAX_PEOPLE_LOOKUP);
        assert!(snapshot.has_unresolved_rows());
    }

    #[test]
    fn gracefully_handles_no_priority_or_reactions() {
        let post = post(r#"{"id":"p","user_id":"author"}"#);
        assert!(from_post(&post, PeopleKind::Acknowledgements).rows.is_empty());
        assert!(from_post(&post, PeopleKind::Reactions).rows.is_empty());
    }
}
