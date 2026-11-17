# Mattermost Lite v0.10 — daily workflow improvements

New native capabilities:
- Search facet bar: current user, current channel, posts with attached files.
- Search result cards show their originating channel, timestamp and matched terms highlighted in plain text (case-sensitive).
- Reaction selector: 21 frequently used emoji and authenticated server-side custom emoji search (up to 50 matches retained), plus manual shortname fallback.
- Native generic Windows notifications for confirmed mentions and direct/group conversations, respecting per-channel `desktop` preferences and manual DND. No message content is exposed to Windows notifications.
- Quote/copy messages; quoted replies are capped at 40 lines × 240 Unicode code points per line to prevent unbounded draft growth.
- Ctrl+Enter sends the focused channel or thread draft.

Still missing:
- Fully selection-aware rich text editor, complete Unicode emoji catalog and custom emoji images.
- Exact mention notifications for historic posts without websocket metadata.
- System tray, persistent drafts and account profiles, desktop call/screen sharing, Boards, Playbooks and plugin parity.
- Full visual pixel parity, authorized live server API tests, device-level memory/CPU benchmarks.

The client is natively implemented in Rust and egui, not Electron. Authentication stays within the authorized Mattermost server; SSO is explicitly excluded.

Security: No hard-coded server addresses, tokens, credentials, internal URLs or organization names are included in the repository or PR.
