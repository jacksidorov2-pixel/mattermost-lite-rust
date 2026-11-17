# Mattermost Lite v0.8: threads, custom status and channel members

This version extends the existing native egui/Rust client without Electron, SSO or a browser engine.

## Implemented
- Follow and unfollow a discussion through official Mattermost API v4.
- Browse up to 60 followed discussions for a selected team, with reply and unread counts; open the source discussion.
- Set custom status text, emoji name and duration; clear current custom status. UI session label is not synchronized after restarting the app, although the server stores the status.
- Remove another member from a public/private channel using an explicit confirmation dialog. Server permissions are enforced. The current user cannot remove themselves using this path; use Leave Channel.
- The existing bounded post history, avatar cache and no-credentials-on-disk policy remain unchanged.

## Limitations
- The tracked discussions list fetches one page; older followed discussions require pagination.
- A follow button may show an unfollowed state for a thread not present in that first page, but following it remains idempotent.
- Custom status is not read from the server on startup; changing it persists server-side but the header indicator is session-only.
- No tray, calls, audio, screensharing, Boards, Playbooks or plugin compatibility yet.
- CI only compiles and runs unit tests; authorized integration tests against a disposable Mattermost server and RAM benchmarks remain pending.
- SSO explicitly excluded per user request.
