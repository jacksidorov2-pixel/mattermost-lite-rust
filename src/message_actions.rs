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

/// Actions are anchored to the panel's right edge, including for a one-word post.
pub fn row_hover_rect(row: eframe::egui::Rect, viewport: eframe::egui::Rect) -> eframe::egui::Rect {
    use eframe::egui::{pos2, Rect};
    Rect::from_min_max(pos2(viewport.left(), row.top()), pos2(viewport.right(), row.bottom()))
        .intersect(viewport)
}

/// A hover hit only affects the message under the pointer in the active
/// scroll panel; stale pointers outside the visible scroll rect are ignored.
pub fn next_hovered<'a>(
    pointer_in_scroll: bool,
    pointed_post: Option<&'a str>,
) -> Option<&'a str> {
    if pointer_in_scroll { pointed_post } else { None }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKind { More, Reactions }

/// Owned by the post and panel. Pointer motion never dismisses or switches it.
pub fn popup_button(
    ui: &eframe::egui::Ui,
    button: &eframe::egui::Response,
    kind: PopupKind,
    open: &mut Option<PopupKind>,
    contents: impl FnOnce(&mut eframe::egui::Ui) -> bool,
) {
    use eframe::egui::{self, Align, Frame, Layout, Order};
    if button.clicked() {
        *open = if *open == Some(kind) { None } else { Some(kind) };
    }
    if *open != Some(kind) { return; }
    let id = button.id.with("post_action_popup");
    let popup = egui::Area::new(id)
        .order(Order::Foreground)
        .movable(false)
        .fixed_pos(button.rect.left_bottom())
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(205.0);
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().screen_rect().height() - 36.0).max(60.0))
                    .show(ui, |ui| ui.with_layout(Layout::top_down_justified(Align::Min), contents).inner)
                    .inner
            }).inner
        });
    if popup.inner || ui.input(|input| input.key_pressed(egui::Key::Escape))
        || (button.clicked_elsewhere() && popup.response.clicked_elsewhere())
    {
        *open = None;
    }
}

/// The toolbar starts with Mattermost's defaults. A successful addition moves
/// that emoji to the front. Keep only the three visible names in memory.
pub struct QuickReactions([String; 3]);

impl Default for QuickReactions {
    fn default() -> Self {
        Self(["thumbsup", "grinning", "white_check_mark"].map(String::from))
    }
}

impl QuickReactions {
    pub fn names(&self) -> &[String; 3] { &self.0 }

    pub fn added(&mut self, name: String) {
        let index = self.0.iter().position(|entry| *entry == name).unwrap_or(2);
        self.0[..=index].rotate_right(1);
        self.0[0] = name;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reactions_keep_three_unique_names_in_recent_order() {
        let mut quick = QuickReactions::default();
        assert_eq!(quick.names(), &["thumbsup", "grinning", "white_check_mark"]);
        quick.added("company_fox".into());
        quick.added("grinning".into());
        quick.added("grinning".into());
        assert_eq!(quick.names(), &["grinning", "company_fox", "thumbsup"]);
    }
    #[test]
    fn pointer_can_cross_another_button_and_select_an_off_row_action() {
        use eframe::egui::{self, pos2, vec2, Event, PointerButton, Pos2};
        let ctx = egui::Context::default();
        let mut open = None;
        let mut frame = |events: Vec<Event>| {
            let mut buttons = [Pos2::ZERO; 3];
            let mut selected = false;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0))),
                events, ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let text = egui::Rect::from_min_size(pos2(12.0, 48.0), vec2(25.0, 34.0));
                let panel = egui::Rect::from_min_size(pos2(8.0, 10.0), vec2(616.0, 400.0));
                let in_row = ctx.pointer_hover_pos().is_some_and(|p| row_hover_rect(text, panel).contains(p));
                if !in_row && open.is_none() { return; }
                egui::Area::new(egui::Id::new("toolbar")).fixed_pos(pos2(445.0, 50.0))
                    .order(egui::Order::Foreground).movable(false).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let reactions = ui.button("reactions");
                        buttons[0] = reactions.rect.center();
                        popup_button(ui, &reactions, PopupKind::Reactions, &mut open, |_| false);
                        let more = ui.button("more");
                        buttons[1] = more.rect.center();
                        popup_button(ui, &more, PopupKind::More, &mut open, |ui| {
                            ui.add_space(75.0);
                            let item = ui.button("choose");
                            buttons[2] = item.rect.center();
                            selected |= item.clicked();
                            item.clicked()
                        });
                    });
                });
            });
            (open, buttons, selected)
        };
        let motion = |pos| vec![Event::PointerMoved(pos)];
        let click = |pos, pressed| vec![Event::PointerMoved(pos), Event::PointerButton {
            pos, button: PointerButton::Primary, pressed, modifiers: Default::default(),
        }];
        frame(motion(pos2(20.0, 55.0)));
        let (_, buttons, _) = frame(motion(pos2(20.0, 55.0)));
        for x in [50.0, 120.0, 240.0, 380.0, 440.0] {
            let (_, live, _) = frame(motion(pos2(x, 55.0)));
            assert_ne!(live[1], Pos2::ZERO, "toolbar disappeared before reaching More at {x}");
        }
        frame(motion(buttons[1]));
        frame(click(buttons[1], true));
        assert_eq!(frame(click(buttons[1], false)).0, Some(PopupKind::More));
        assert_eq!(frame(motion(buttons[0])).0, Some(PopupKind::More));
        let (state, buttons, _) = frame(motion(pos2(420.0, 210.0)));
        assert_eq!(state, Some(PopupKind::More));
        let item = buttons[2];
        assert!(item.y > 90.0);
        frame(motion(item));
        frame(click(item, true));
        let (state, _, selected) = frame(click(item, false));
        assert!(selected);
        assert_eq!(state, None);
    }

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
