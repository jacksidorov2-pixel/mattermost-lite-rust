use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub position: String,
    #[serde(default)]
    pub email: String,
    /// Server-side notification preferences exposed only to the authenticated
    /// user. Never persisted to the global local UI-preferences file.
    #[serde(default)]
    pub notify_props: HashMap<String, String>,
    #[serde(default, rename = "props", deserialize_with = "read_custom_status")]
    pub custom_status: Option<CustomStatus>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CustomStatus {
    pub text: String,
    pub emoji: String,
    pub expires_at: String,
}

fn read_custom_status<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<CustomStatus>, D::Error> {
    #[derive(Deserialize)]
    struct Props { #[serde(default, rename = "customStatus")] status: Option<String> }
    let props = Option::<Props>::deserialize(deserializer)?;
    Ok(props.and_then(|p| p.status).and_then(|s| serde_json::from_str(&s).ok()))
}

impl CustomStatus {
    pub fn active(&self) -> bool {
        if self.text.is_empty() && self.emoji.is_empty() { return false; }
        self.expires_at.is_empty() || self.expires_at.starts_with("0001-01-01")
            || chrono::DateTime::parse_from_rfc3339(&self.expires_at)
                .is_ok_and(|expires| expires.timestamp() > chrono::Utc::now().timestamp())
    }
}

impl User {
    pub fn label(&self) -> String {
        let name = format!("{} {}", self.first_name, self.last_name);
        let name = name.trim();
        if name.is_empty() { self.username.clone() } else { name.into() }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ChannelBookmark {
    pub id: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub link_url: String,
    #[serde(default)]
    pub file_id: String,
    #[serde(default)]
    pub target_id: String,
    #[serde(default)]
    pub emoji: String,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub delete_at: i64,
    #[serde(default, rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CustomEmoji {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub creator_id: String,
    #[serde(default)]
    pub create_at: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Preference {
    pub category: String,
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Team {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub name: String,
}

impl Team {
    pub fn label(&self) -> &str {
        if self.display_name.is_empty() { &self.name } else { &self.display_name }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct UserStatus {
    pub user_id: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SidebarCategory {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub channel_ids: Vec<String>,
    #[serde(default)]
    pub sorting: String,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OrderedSidebarCategories {
    #[serde(default)]
    pub categories: Vec<SidebarCategory>,
    #[serde(default)]
    pub order: Vec<String>,
}

impl OrderedSidebarCategories {
    pub fn in_display_order(mut self) -> Vec<SidebarCategory> {
        let order = self.order;
        self.categories.sort_by_key(|cat| order.iter().position(|id| id == &cat.id).unwrap_or(usize::MAX));
        self.categories
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ChannelMember {
    pub channel_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub notify_props: HashMap<String, String>,
    #[serde(default)]
    pub msg_count: i64,
    #[serde(default)]
    pub mention_count: i64,
    #[serde(default)]
    pub last_viewed_at: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Channel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub team_id: String,
    #[serde(default)]
    pub total_msg_count: i64,
    #[serde(default)]
    pub last_post_at: i64,
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

impl Channel {
    pub fn label(&self, users: &HashMap<String, String>, my_id: &str) -> String {
        if self.kind == "D" {
            if let Some(other) = self.name.split("__").find(|id| *id != my_id) {
                if let Some(name) = users.get(other) {
                    return format!("@{name}");
                }
            }
        }
        let name = if self.display_name.is_empty() { &self.name } else { &self.display_name };
        if self.kind == "D" { format!("ЛС · {name}") } else { format!("# {name}") }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FileInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub extension: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub has_preview_image: bool,
}

impl FileInfo {
    pub fn display_name(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() { "Вложение".to_owned() }
        else { name.chars().take(120).collect() }
    }
    pub fn display_size(&self) -> String {
        let size = self.size.max(0) as f64;
        if size >= 1_048_576.0 { format!("{:.1} МБ", size / 1_048_576.0) }
        else if size >= 1024.0 { format!("{:.1} КБ", size / 1024.0) }
        else { format!("{} Б", self.size.max(0)) }
    }
    pub fn previewable(&self) -> bool {
        if self.has_preview_image { return true; }
        let extension = self.extension.to_ascii_lowercase();
        matches!(self.mime_type.as_str(),
            "image/jpeg" | "image/png" | "image/gif" | "image/webp")
            || matches!(extension.as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp")
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct PostMetadata {
    #[serde(default)]
    pub reactions: Vec<PostReaction>,
    /// Priority and acknowledgments are supplied by Mattermost as part
    /// of the post metadata. Older servers omit this field altogether.
    #[serde(default)]
    pub priority: Option<PostPriority>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct PostPriority {
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub requested_ack: bool,
    #[serde(default)]
    pub persistent_notifications: bool,
    #[serde(default)]
    pub acknowledgements: Vec<PostAcknowledgement>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PostAcknowledgement {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub post_id: String,
    #[serde(default)]
    pub acknowledged_at: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PostReaction {
    pub emoji_name: String,
    pub user_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Post {
    pub id: String,
    pub user_id: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub message: String,
    /// Mattermost emits channel membership and setting changes as system_* posts.
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub root_id: String,
    /// Number of replies reported by Mattermost for this thread's root post.
    #[serde(default)]
    pub reply_count: i64,
    #[serde(default)]
    pub last_reply_at: i64,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub create_at: i64,
    #[serde(default)]
    pub update_at: i64,
    #[serde(default)]
    pub edit_at: i64,
    #[serde(default)]
    pub delete_at: i64,
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub metadata: PostMetadata,
}

impl Post {
    pub fn set_reaction(&mut self, user: &str, name: &str, added: bool) {
        let reactions = &mut self.metadata.reactions;
        let matches = |r: &PostReaction| r.user_id == user && r.emoji_name == name;
        if !added {
            reactions.retain(|r| !matches(r));
        } else if !reactions.iter().any(matches) {
            reactions.push(PostReaction { user_id: user.into(), emoji_name: name.into() });
        }
    }

    /// A thread reply belongs only to the discussion panel, never the main timeline.
    pub fn is_channel_root(&self) -> bool { self.root_id.is_empty() }
    pub fn is_system(&self) -> bool { self.kind.starts_with("system_") }
    pub fn system_summary(&self) -> String {
        if !self.message.trim().is_empty() {
            return self.message.chars().take(320).collect();
        }
        match self.kind.as_str() {
            "system_add_to_channel" | "system_join_channel" | "system_join_leave"
                => "Участник присоединился к каналу".into(),
            "system_remove_from_channel" | "system_leave_channel" | "system_add_remove"
                => "Участник покинул канал".into(),
            "system_header_change" => "Обновлён заголовок канала".into(),
            "system_purpose_change" => "Обновлено описание канала".into(),
            "system_displayname_change" => "Переименован канал".into(),
            "system_channel_deleted" => "Канал архивирован".into(),
            "system_channel_restored" => "Канал восстановлен".into(),
            _ => "Системное событие".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ScheduledPost {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub root_id: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub scheduled_at: i64,
    #[serde(default)]
    pub error_code: String,
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub repeat_type: String,
    #[serde(default)]
    pub repeat_timezone: String,
    /// Preserve server properties, metadata and unknown fields when updating.
    /// The official client sends the complete ScheduledPost in its PUT request.
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl ScheduledPost {
    pub fn can_edit_as_text(&self) -> bool {
        self.file_ids.is_empty()
            && self.repeat_type.is_empty()
            && self.extra.get("type").and_then(serde_json::Value::as_str)
                .is_none_or(|kind| kind.is_empty())
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct FollowedThread {
    pub id: String,
    #[serde(default)]
    pub post: Option<Post>,
    #[serde(default)]
    pub reply_count: i64,
    #[serde(default)]
    pub unread_replies: i64,
    #[serde(default)]
    pub unread_mentions: i64,
    #[serde(default)]
    pub last_reply_at: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FollowedThreadsPage {
    #[serde(default)]
    pub threads: Vec<FollowedThread>,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub total_unread_threads: i64,
}

/// File search returns metadata only. Keep the existing FileInfo used by previews
/// unchanged; source identifiers and date belong to the search result.
#[derive(Clone, Debug, Deserialize)]
pub struct FileSearchHit {
    #[serde(flatten)]
    pub info: FileInfo,
    #[serde(default)]
    pub post_id: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub create_at: i64,
    #[serde(default)]
    pub delete_at: i64,
}

pub const FILE_SEARCH_LIMIT: usize = 60;

#[derive(Debug, Deserialize)]
pub struct FileSearchPage {
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    file_infos: HashMap<String, Option<FileSearchHit>>,
}

impl FileSearchPage {
    /// Preserve the server's ranking; reject mismatched, deleted and repeated
    /// IDs, and never retain more than one bounded result page.
    pub fn into_hits(self) -> Vec<FileSearchHit> {
        let mut files = self.file_infos;
        self.order.into_iter().filter_map(|id| {
            let hit = files.remove(&id).flatten()?;
            (hit.info.id == id && hit.delete_at == 0 && !id.is_empty()
                && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
                .then_some(hit)
        }).take(FILE_SEARCH_LIMIT).collect()
    }
}

#[derive(Debug, Deserialize)]
pub struct PostsPage {
    pub order: Vec<String>,
    pub posts: HashMap<String, Post>,
}

impl PostsPage {
    pub fn chronological(self) -> Vec<Post> {
        let mut posts = self.posts;
        let mut result: Vec<Post> = self.order.iter().filter_map(|id| posts.remove(id)).collect();
        result.reverse();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_search_page_preserves_order_and_filters_bad_entries() {
        let page: FileSearchPage = serde_json::from_value(serde_json::json!({
            "order": ["b", "missing", "a", "b", "gone", "wrong", "null", "../bad"],
            "file_infos": {
                "a": {"id": "a", "name": "отчёт.pdf", "post_id": "p1", "channel_id": "c1", "size": 20},
                "b": {"id": "b", "name": "report.xlsx"},
                "gone": {"id": "gone", "delete_at": 1},
                "wrong": {"id": "other"},
                "null": null,
                "../bad": {"id": "../bad"}
            }
        })).unwrap();
        let hits = page.into_hits();
        assert_eq!(hits.iter().map(|h| h.info.id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        assert_eq!(hits[1].post_id, "p1");
        assert_eq!(hits[1].info.display_name(), "отчёт.pdf");
    }

    #[test]
    fn file_search_page_is_bounded_even_if_server_returns_extra_items() {
        let ids: Vec<String> = (0..100).map(|i| format!("id{i}")).collect();
        let infos: HashMap<String, Option<FileSearchHit>> = ids.iter().map(|id| {
            let hit = serde_json::from_value(serde_json::json!({"id": id})).unwrap();
            (id.clone(), Some(hit))
        }).collect();
        let hits = FileSearchPage { order: ids, file_infos: infos }.into_hits();
        assert_eq!(hits.len(), FILE_SEARCH_LIMIT);
        assert_eq!(hits[59].info.id, "id59");
    }

    #[test]
    fn custom_status_uses_mattermost_props_and_expiry() {
        let parse = |props| serde_json::from_value::<User>(serde_json::json!({"id":"a","props":props})).unwrap();
        let user = parse(serde_json::json!({"customStatus":r#"{"emoji":"coffee","text":"Перерыв","expires_at":"0001-01-01T00:00:00Z"}"#}));
        let status = user.custom_status.unwrap();
        assert_eq!(status.text, "Перерыв");
        assert!(status.active());
        assert!(!CustomStatus { expires_at: "2000-01-01T00:00:00Z".into(), ..status }.active());
        assert!(parse(serde_json::json!({"customStatus":"invalid"})).custom_status.is_none());
        assert!(parse(serde_json::Value::Null).custom_status.is_none());
    }

    #[test]
    fn raster_attachments_can_use_original_when_server_preview_missing() {
        let file: FileInfo = serde_json::from_str(
            r#"{"id":"abc","extension":"PNG","mime_type":"application/octet-stream","has_preview_image":false}"#).unwrap();
        assert!(file.previewable());
        let unknown: FileInfo = serde_json::from_str(
            r#"{"id":"other","extension":"pdf","mime_type":"application/pdf"}"#).unwrap();
        assert!(!unknown.previewable());
    }

    #[test]
    fn distinguishes_mattermost_system_events_from_regular_user_posts() {
        let system: Post = serde_json::from_str(
            r#"{"id":"s1","user_id":"u1","type":"system_add_to_channel","message":"Alice added Bob"}"#).unwrap();
        assert!(system.is_system());
        assert_eq!(system.system_summary(), "Alice added Bob");
        let system_empty: Post = serde_json::from_str(
            r#"{"id":"s2","user_id":"u1","type":"system_join_channel"}"#).unwrap();
        assert!(system_empty.is_system());
        assert!(system_empty.system_summary().contains("присоединился"));
        let user: Post = serde_json::from_str(
            r#"{"id":"p1","user_id":"u1","message":"hi"}"#).unwrap();
        assert!(!user.is_system());
        assert!(user.is_channel_root());
    }

    #[test]
    fn scheduled_edit_preserves_unknown_server_fields_and_blocks_special_posts() {
        let post: ScheduledPost = serde_json::from_str(
            r#"{"id":"a","user_id":"u","channel_id":"c","message":"test","scheduled_at":1795000000000,"props":{"custom":"retained"},"file_ids":[]}"#
        ).unwrap();
        assert!(post.can_edit_as_text());
        let round_trip = serde_json::to_value(&post).unwrap();
        assert_eq!(round_trip["props"]["custom"], "retained");
        let with_file: ScheduledPost = serde_json::from_str(
            r#"{"id":"a","file_ids":["file1"]}"#).unwrap();
        assert!(!with_file.can_edit_as_text());
        let recurring: ScheduledPost = serde_json::from_str(
            r#"{"id":"a","repeat_type":"weekly"}"#).unwrap();
        assert!(!recurring.can_edit_as_text());
        let special: ScheduledPost = serde_json::from_str(
            r#"{"id":"a","type":"custom_post_type"}"#).unwrap();
        assert!(!special.can_edit_as_text());
    }

    #[test]
    fn parses_scheduled_post_map_from_server() {
        let map: HashMap<String, Vec<ScheduledPost>> = serde_json::from_str(
            r#"{"chan1":[{"id":"schedule1","user_id":"u1","channel_id":"chan1","root_id":"","message":"Hello","scheduled_at":1795000000000}],"chan2":[]}"#
        ).unwrap();
        assert_eq!(map["chan1"][0].message, "Hello");
        assert_eq!(map["chan1"][0].scheduled_at, 1_795_000_000_000);
        assert!(map["chan2"].is_empty());
    }

    #[test]
    fn file_info_displays_name_size_and_preview_capability() {
        let file: FileInfo = serde_json::from_str(
            r#"{"id":"f","name":"отчёт.pdf","mime_type":"application/pdf","size":2048,"has_preview_image":false}"#
        ).unwrap();
        assert_eq!(file.display_name(), "отчёт.pdf");
        assert_eq!(file.display_size(), "2.0 КБ");
        assert!(!file.previewable());
        let image: FileInfo = serde_json::from_str(
            r#"{"id":"i","name":"photo.png","mime_type":"image/png","has_preview_image":true}"#
        ).unwrap();
        assert!(image.previewable());
    }

    #[test]
    fn distinguishes_root_posts_from_thread_replies() {
        let mut root: Post = serde_json::from_str(
            r#"{"id":"r","user_id":"u","root_id":"","message":"root"}"#).unwrap();
        assert!(root.is_channel_root());
        root.root_id = "r".into();
        assert!(!root.is_channel_root());
    }

    #[test]
    fn categories_keep_server_order() {
        let one = SidebarCategory {
            id: "a".into(), display_name: "A".into(),
            kind: "custom".into(), channel_ids: vec![], sorting: String::new(), collapsed: false
        };
        let two = SidebarCategory {
            id: "b".into(), display_name: "B".into(),
            kind: "custom".into(), channel_ids: vec![], sorting: String::new(), collapsed: true
        };
        let result = OrderedSidebarCategories {
            categories: vec![one, two], order: vec!["b".into(), "a".into()]
        }.in_display_order();
        assert_eq!(result[0].id, "b");
        assert!(result[0].collapsed);
    }

    #[test]
    fn thread_page_accepts_missing_optional_fields() {
        let parsed: FollowedThreadsPage = serde_json::from_str(
            r#"{"threads":[{"id":"abc"}],"total":1}"#).unwrap();
        assert_eq!(parsed.threads.len(), 1);
        assert!(parsed.threads[0].post.is_none());
        assert_eq!(parsed.threads[0].unread_replies, 0);
    }

    #[test]
    fn accepts_channel_file_and_link_bookmarks() {
        let link: ChannelBookmark = serde_json::from_str(
            r#"{"id":"a","display_name":"Ссылка","type":"link","link_url":"https://example.com"}"#
        ).unwrap();
        let file: ChannelBookmark = serde_json::from_str(
            r#"{"id":"b","display_name":"Отчёт","type":"file","file_id":"file1"}"#
        ).unwrap();
        assert_eq!(link.kind, "link");
        assert_eq!(file.file_id, "file1");
    }

    #[test]
    fn custom_emoji_tracks_uploader() {
        let found: CustomEmoji = serde_json::from_str(
            r#"{"id":"abc","name":"my_cat","creator_id":"alice","create_at":123}"#).unwrap();
        assert_eq!(found.creator_id, "alice");
        assert_eq!(found.create_at, 123);
    }

    #[test]
    fn accepts_custom_emoji_from_server() {
        let found: CustomEmoji = serde_json::from_str(
            r#"{"id":"123","name":"release_ok","creator_id":"ignored"}"#).unwrap();
        assert_eq!(found.name, "release_ok");
    }

    #[test]
    fn user_display_name() {
        let u = User { id: "id".into(), username: "alice".into(), first_name: "Alice".into(), last_name: "A".into(), nickname: String::new(), position: String::new(), email: String::new(), notify_props: HashMap::new(), custom_status: None };
        assert_eq!(u.label(), "Alice A");
    }

    #[test]
    fn current_user_notification_properties_are_deserialized() {
        let user: User = serde_json::from_str(
            r#"{"id":"current","username":"me","notify_props":{"desktop":"mention","email":"true","push":"all","mention_keys":"private-keywords"}}"#).unwrap();
        assert_eq!(user.notify_props.get("desktop").map(String::as_str), Some("mention"));
        assert_eq!(user.notify_props.get("mention_keys").map(String::as_str),
            Some("private-keywords"));
        let older: User = serde_json::from_str(r#"{"id":"older"}"#).unwrap();
        assert!(older.notify_props.is_empty());
    }

    #[test]
    fn root_reply_count_is_parsed_when_present_and_zero_when_missing() {
        let post: Post = serde_json::from_str(r#"{
            "id":"root1", "user_id":"u1", "root_id":"",
            "reply_count":20, "last_reply_at":1770000000000
        }"#).unwrap();
        assert_eq!(post.reply_count, 20);
        assert!(post.is_channel_root());
        let legacy: Post = serde_json::from_str(
            r#"{"id":"root2", "user_id":"u2"}"#).unwrap();
        assert_eq!(legacy.reply_count, 0);
    }

    #[test]
    fn post_order_is_chronological() {
        let p1 = Post { id: "1".into(), user_id: "u".into(), channel_id: "c".into(), message: "old".into(), kind: String::new(), root_id: String::new(), reply_count: 0, last_reply_at: 0, is_pinned: false, create_at: 1, update_at: 1, edit_at: 0, delete_at: 0, file_ids: vec![], metadata: PostMetadata::default() };
        let p2 = Post { id: "2".into(), user_id: "u".into(), channel_id: "c".into(), message: "new".into(), kind: String::new(), root_id: String::new(), reply_count: 0, last_reply_at: 0, is_pinned: false, create_at: 2, update_at: 2, edit_at: 0, delete_at: 0, file_ids: vec![], metadata: PostMetadata::default() };
        let page = PostsPage { order: vec!["2".into(), "1".into()], posts: HashMap::from([("1".into(), p1), ("2".into(), p2)]) };
        assert_eq!(page.chronological()[0].id, "1");
    }
}


#[cfg(test)]
mod priority_metadata_tests {
    use super::*;
    #[test]
    fn old_servers_without_priority_deserialize_as_default() {
        let p: Post = serde_json::from_value(serde_json::json!({
            "id":"post1", "user_id":"person", "channel_id":"channel",
            "message":"Standard post"
        })).unwrap();
        assert!(p.metadata.priority.is_none());
    }
    #[test]
    fn urgent_post_acknowledgements_are_typed_and_accessible() {
        let p: Post = serde_json::from_value(serde_json::json!({
            "id":"post2", "user_id":"person", "message":"Critical",
            "metadata":{"priority":{"priority":"urgent","requested_ack":true,
                "persistent_notifications":true,
                "acknowledgements":[{"post_id":"post2","user_id":"me","acknowledged_at":100}]
            }}
        })).unwrap();
        let priority=p.metadata.priority.unwrap();
        assert_eq!(priority.priority, "urgent");
        assert!(priority.requested_ack);
        assert!(priority.persistent_notifications);
        assert_eq!(priority.acknowledgements[0].user_id, "me");
        assert_eq!(priority.acknowledgements[0].acknowledged_at, 100);
    }
}
