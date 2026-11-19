//! Composer keyboard affordances: policy and safe, scoped edit targeting.
//! Neither function changes server state or stores message content.
use crate::model::Post;

/// Return whether a plain Enter (not Shift/Ctrl/Alt/Command or a key repeat)
/// should send rather than insert a newline. Ctrl+Enter is handled separately.
pub fn plain_enter_sends(
    enter_to_send: bool, editor_focused: bool, mentions_open: bool,
    pending: bool, pressed: bool, repeated: bool,
    ctrl: bool, shift: bool, alt: bool, command: bool,
) -> bool {
    enter_to_send && editor_focused && !mentions_open && !pending
        && pressed && !repeated && !ctrl && !shift && !alt && !command
}

/// The edit shortcut only considers loaded posts from the active context.
/// The most recent own text message is chosen by timestamp, not by buffer
/// position, and server permissions are still authoritative on save.
pub fn latest_editable_post<'a>(
    posts: &'a [Post], my_id: &str, channel_id: &str, root_id: &str,
) -> Option<&'a Post> {
    if my_id.is_empty() || channel_id.is_empty() { return None; }
    posts.iter().filter(|post| {
        post.user_id == my_id
            && post.channel_id == channel_id
            && post.root_id == root_id
            && post.delete_at == 0
            && post.create_at > 0
            && !post.is_system()
            && !post.message.trim().is_empty()
    }).max_by_key(|post| post.create_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_post(id: &str, author: &str, channel: &str,
        root: &str, time: i64, text: &str) -> Post {
        serde_json::from_value(serde_json::json!({
            "id": id, "user_id": author, "channel_id": channel,
            "root_id": root, "create_at": time, "message": text
        })).expect("test post")
    }

    #[test]
    fn enter_mode_never_overrides_shift_ctrl_or_composer_suggestions() {
        assert!(plain_enter_sends(true, true, false, false,
            true, false, false, false, false, false));
        assert!(!plain_enter_sends(false, true, false, false,
            true, false, false, false, false, false));
        assert!(!plain_enter_sends(true, true, false, false,
            true, false, false, true, false, false));
        assert!(!plain_enter_sends(true, true, false, false,
            true, false, true, false, false, false));
        assert!(!plain_enter_sends(true, true, false, false,
            true, false, false, false, true, false));
        assert!(!plain_enter_sends(true, true, true, false,
            true, false, false, false, false, false));
        assert!(!plain_enter_sends(true, true, false, true,
            true, false, false, false, false, false));
        assert!(!plain_enter_sends(true, false, false, false,
            true, false, false, false, false, false));
        assert!(!plain_enter_sends(true, true, false, false,
            true, true, false, false, false, false));
    }

    #[test]
    fn up_arrow_only_edits_active_channel_own_latest_text_post() {
        let posts = vec![
            make_post("first", "me", "channel-a", "", 100, "older"),
            make_post("other", "other", "channel-a", "", 700, "new from someone"),
            make_post("reply", "me", "channel-a", "thread", 900, "reply"),
            make_post("outside", "me", "channel-b", "", 999, "foreign"),
            make_post("latest", "me", "channel-a", "", 500, "my latest"),
        ];
        let selected = latest_editable_post(&posts, "me", "channel-a", "").unwrap();
        assert_eq!(selected.id, "latest");
        assert_eq!(latest_editable_post(&posts, "me", "channel-a", "thread")
            .unwrap().id, "reply");
        assert!(latest_editable_post(&posts, "me", "missing", "").is_none());
        assert!(latest_editable_post(&posts, "someone", "channel-a", "").is_none());
    }

    #[test]
    fn empty_deleted_system_and_file_only_posts_are_not_auto_edited() {
        let mut system = make_post("system", "me", "a", "", 600, "joined");
        system.kind = "system_join_channel".into();
        let mut deleted = make_post("deleted", "me", "a", "", 500, "hidden");
        deleted.delete_at = 600;
        let posts = vec![
            make_post("ok", "me", "a", "", 100, "editable"),
            make_post("empty", "me", "a", "", 400, ""),
            deleted, system,
        ];
        assert_eq!(latest_editable_post(&posts, "me", "a", "").unwrap().id, "ok");
    }
}
