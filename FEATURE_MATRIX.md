# Native Mattermost Lite — feature coverage (2026-11)

This is a clean-room Rust implementation of the familiar Mattermost channel layout. It is not the official client and is not pixel-identical. No Electron/Chromium/embedded webview.

| Area | Current v2 status |
|---|---|
| Server login by username/password, optional MFA code, personal token | Implemented |
| Multiple teams and team rail | Implemented; team list via API |
| Sidebar: channels, DMs, favorites, unread filter | Implemented (favorites are session-local) |
| Chat posts and compose | Implemented |
| Thread replies in right panel | Implemented |
| Search across channels | Implemented through REST API |
| Edit / delete own messages | Implemented; server permissions apply |
| Emoji reactions and counters | Basic six-emoji picker, displays server reactions when present |
| Limited Markdown display | Basic headings, bullets, quotes, code fences; rich formatting incomplete |
| Unread counts | API-based where supported; periodically refreshed |
| Realtime WebSocket | Event stream, reconnect, REST resync and fallback polling; live-server integration test pending |
| Channel discovery, group DMs, mentions autocomplete | Planned |
| File upload/download | Implemented via native OS dialogs, streaming HTTP | 
| Image previews | Server previews rendered inline when available; bounded cache and downloads |
| Search highlighting, message navigation/permalink | Planned |
| Desktop notifications, sounds, tray icon | Planned |
| Encrypted local account storage, keychain, auto-login | Planned; currently no credential persistence |
| SSO/Keycloak/SAML, system-browser flows | Planned, requires server configuration and security review |
| Calls, screen sharing, Boards, Playbooks | Not yet supported, would require dedicated native integrations |
| Enterprise and plugin-specific features | Not supported |

**Security**: Never deploy or enter organizational credentials into an unreviewed build. The client may differ from corporate security controls enforced by the official app. Validate the server's authentication and compliance settings before use.

**Memory**: No performance numbers are claimed. Measure idle and loaded process memory (private bytes / working set) on the target Windows machine, alongside the official client, and record them before optimization claims.

**Testing**: CI runs Rust tests and builds an unsigned Windows x64 binary; it does not prove connectivity to a production Mattermost instance.
