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

## v0.10 mention-aware notifications
The client now parses authenticated Mattermost websocket posted events, including the JSON-encoded recipient ID list in `data.mentions` and the `data.channel_type` field. The OS toast remains generic: no body, title, sender or internal address.

- `desktop=none`: suppress.
- `desktop=mention`: notify only when the current user is explicitly mentioned, or for a DM/group conversation.
- `desktop=all` and fallback/default: generic notification.
- Own messages and messages in the currently selected channel are not surfaced as background toasts.
- Manual user DND suppresses local notifications.
- Notifications remain opt-in and rate limited to one every 10 seconds.

Unsupported/faulty websocket mention metadata is treated as no verified mention instead of guessing based on message contents. This is limited to desktop client alerts, not a replacement for server push notifications.

## v0.19 diagnostics
- Local notifications are enabled by default; the bell and tray menu still allow disabling them. Channel-specific desktop=none / mention and DND filters remain authoritative.
- In the profile menu, "Проверить уведомления" requests a generic Windows test toast. Success only confirms the notification API accepted it; user must check Windows settings and Focus Assist if not visible.
- Real notification failures now surface an error in the client instead of disappearing silently.
- Toasts never contain message text, internal channel names, sender identity, or server URLs. A channel can be visited from the tray's last-alert action.

## v0.22 native Windows toast identity
The old default `notify-rust` Windows backend sent notifications with the PowerShell AppUserModelID. The app now registers a per-user Start Menu shortcut with its own `MattermostLite.NativeChat` AUMID through Windows COM and supplies that ID to every `notify-rust` toast. This requires Windows shell/notification permission; startup registration failures do not escalate privileges or run PowerShell. A successful toast API call is **not** proof that a banner will display, because Windows notification settings and enterprise policy control visibility.

Tray actions now restore the viewport from the Win32 tray callback, and a hidden UI requests periodic repaints rather than relying only on events in a hidden window.

## v0.28 — content and activation
- Toast body now includes a short sanitized excerpt of the actual WebSocket post message and sender; the UI offers a toggle to hide content (important on shared/locked Windows desktops).
- Clicking a toast while Mattermost Lite is running navigates via JumpToPost or JumpToReply, restoring from tray.
- Notifications can be generic again via the privacy toggle. No post bodies or user credentials are stored on disk by Lite.
- The notification popup is handled by Windows and depends on per-app notification permissions, Do Not Disturb and corporate policy.
- Cold-start activation while the app is *not running* still requires a dedicated registered COM activator; not claimed as implemented.
