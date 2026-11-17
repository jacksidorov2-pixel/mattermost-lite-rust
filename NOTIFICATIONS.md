# Notifications (privacy by default)

The bell icon enables generic Windows toasts for events received from WebSocket in channels other than the currently selected one.

- Disabled by default (session-only; no preference persistence).
- Notifications say only **Mattermost Lite — Новое сообщение** and never include channel names or message text.
- Rate limited to one per 10 seconds.
- Events sent by the connected user are ignored when a user ID is present.
- Supported Windows versions and toast attribution depend on the installed notification runtime; no installer registration is provided yet.
- No tray icon, unread badge, click-through handling, DND scheduling or sound settings yet.
