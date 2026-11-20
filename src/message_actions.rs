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
    fn pointer_outside_scroll_cannot_hover_another_post() {
        assert_eq!(next_hovered(false, Some("post")), None);
        assert_eq!(next_hovered(true, None), None);
        assert_eq!(next_hovered(true, Some("post")), Some("post"));
    }
}
