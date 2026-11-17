# Notifications (privacy by default)

The bell icon enables generic Windows toasts for events received from WebSocket in channels other than the currently selected one.

- Disabled by default (session-only; no preference persistence).
- Notifications say only **Mattermost Lite — Новое сообщение** and never include channel names or message text.
- Rate limited to one per 10 seconds.
- Events sent by the connected user are ignored when a user ID is present.
- Supported Windows versions and toast attribution depend on the installed notification runtime; no installer registration is provided yet.
- No tray icon, unread badge, click-through handling, DND scheduling or sound settings yet.

## v0.7 per-channel server preferences
The channel settings dialog now updates the channel header/purpose/title (where authorized) and the current user's desktop notification level using the official Mattermost REST endpoints. The Lite generic toast respects `desktop=none`, and suppresses generic toasts for `mention` until a mention-aware implementation is available (to avoid false mention alerts).
