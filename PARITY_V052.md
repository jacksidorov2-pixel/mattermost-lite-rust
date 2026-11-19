# Mattermost Lite v0.52 — UX corrections

- Enter is the new default for send; Shift+Enter is newline and Ctrl+Enter remains supported. Old v0.51 default-off settings migrate once; later explicit opt-out works.
- Hovering on a message shows a floating reaction/reply/More toolbar. More retains copy, save, edit, delete, pin, unread, reminder, emoji picker and forward actions.
- Channel and thread composers use bottom-up layout and the history fills the remaining height instead of reserving a fixed 208 or 218 pixels.
- Remove persistent red status footer and draft-size banner. Real status is a short, dismissible toast at top-right; active uploads keep progress at bottom.

## Windows acceptance
1. Upgrade over v0.51 saved prefs and press Enter, Shift+Enter, Ctrl+Enter in channel/thread.
2. Hover over multiple messages, open the More menu; actions should not take permanent space or flicker.
3. Resize window and thread pane: composer stays above the bottom edge without blank reserved space.
4. Restart with encrypted drafts: successful restore should not show red footer.
5. Check native keyboard/IME focus and RAM usage against v0.51.
