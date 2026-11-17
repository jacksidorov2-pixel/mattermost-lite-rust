# Mattermost Lite v0.16 — Secure drafts and navigation

## Functionality
- Background-only local persistence of channel and thread drafts, each namespaced to both the Mattermost server address and the actual authenticated Mattermost user ID.
- Draft contents are encrypted by Windows DPAPI for the currently logged-in Windows user. No additional password, network encryption service, or plaintext fallback.
- The database is loaded asynchronously at login, checked for integrity and bounds, and written via an encrypted temporary file and rename. Unreadable/corrupted DPAPI files are not overwritten with an empty file.
- An autosave snapshot runs at most every 2 seconds when the content has changed. A final flush is attempted on graceful exit; unexpected power failures may still lose the last unsaved edits.
- The UI includes a searchable-by-eye drafts listing of channel and discussion drafts, individual deletion, clear-all confirmation, and click-to-return to the correct context.
- Fast channel navigation: Ctrl+Tab forward, Ctrl+Shift+Tab backward, Ctrl+J drafts window, F1 shortcuts.
- No SSO, no stored password, no stored access token, no uploaded draft text before sending.

## Security bounds
- Up to 8 Mattermost accounts in the local encrypted database.
- Up to 48 drafts per account, each up to 32 KiB. Large drafts remain editable in RAM but are not persisted to avoid unbounded disk and memory use.
- The encrypted document may not exceed 2 MiB; only locally installed Windows DPAPI is used.
- Error messages never contain draft text, bearer tokens, login names or message content.
- If DPAPI is unavailable, the client falls back only to in-memory drafts for the current session, with a visible warning.

## Verification
- Unit tests validate bounded snapshots, channel/thread namespace separation and a Windows DPAPI round-trip without writing plaintext files.
- GitHub Windows CI runs Rust tests and produces a native x64 Release build with a checksum.
- Hands-on verification of crash recovery, accessibility, multi-account switching and actual RAM use on the target workstation is still required.

## Typing awareness
- Incoming typed-by-user events are derived from Mattermost's authenticated WebSocket channel and parent thread context; stale indicators expire after 5 seconds.
- Outbound notifications use the standard authenticated typing REST endpoint, which publishes a WebSocket event without sending any draft text. Sent only while editing a nonempty draft, no more than once every 4 seconds per active context.
- The profile menu lets the user opt out; no cross-channel names leak into the active view. Old servers may disable the event without blocking the composer.
