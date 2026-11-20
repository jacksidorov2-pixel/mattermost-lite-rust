//! Lightweight per-message action presentation policy.
//! Always retain accessible "Reactions" and "More" menus. Only extra
//! inline controls collapse; the network/API behavior is unchanged.

/// Keep the verbose inline action buttons only when the user requests the
/// classic layout, points at the message, or has a pending edit/delete.
pub fn show_inline_actions(
    compact_actions: bool, is_hovered: bool,
    editing: bool, deleting: bool, menu_open: bool,
) -> bool {
    !compact_actions || is_hovered || editing || deleting || menu_open
}

/// Match open popup ownership without cloning channel, thread or post IDs.
/// The same post may appear in the channel timeline and its thread panel.
pub fn menu_matches(
    open: Option<(&str, &str, &str)>,
    channel_id: &str, thread_id: &str, post_id: &str,
) -> bool {
    open.is_some_and(|(ch, thread, post)| {
        ch == channel_id && thread == thread_id && post == post_id
    })
}

/// A hover hit only affects the message under the pointer in the active
/// scroll panel; stale pointers outside the visible scroll rect are ignored.
pub fn next_hovered<'a>(
    pointer_in_scroll: bool,
    pointed_post: Option<&'a str>,
) -> Option<&'a str> {
    if pointer_in_scroll { pointed_post } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_mode_hides_extras_until_hover_edit_or_delete() {
        assert!(!show_inline_actions(true, false, false, false, false));
        assert!(show_inline_actions(true, true, false, false, false));
        assert!(show_inline_actions(true, false, true, false, false));
        assert!(show_inline_actions(true, false, false, true, false));
        assert!(show_inline_actions(false, false, false, false, false));
        assert!(show_inline_actions(false, true, false, false, false));
        assert!(show_inline_actions(true, false, false, false, true)); // popup stays visible
        assert!(!show_inline_actions(true, false, false, false, false)); // popup closed
    }
    #[test]
    fn open_popup_is_scoped_to_exact_chat_thread_and_post() {
        let active = Some(("channel", "", "post"));
        assert!(menu_matches(active, "channel", "", "post"));
        assert!(!menu_matches(active, "channel", "thread", "post"));
        assert!(!menu_matches(active, "other", "", "post"));
        assert!(!menu_matches(active, "channel", "", "another"));
        assert!(!menu_matches(None, "channel", "", "post"));
    }

    #[test]
    fn pointer_outside_scroll_cannot_hover_another_post() {
        assert_eq!(next_hovered(false, Some("post")), None);
        assert_eq!(next_hovered(true, None), None);
        assert_eq!(next_hovered(true, Some("post")), Some("post"));
    }
}
