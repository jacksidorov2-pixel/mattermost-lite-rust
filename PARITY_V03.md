# Feature parity — Mattermost Lite (no SSO scope)

## Working code added in v0.3 branch

- Native user directory search with one-to-one and small group direct-channel creation
- Server-side starred channels using the user's Mattermost favorite_channel preferences
- Saved messages using flagged_post preferences; browse saved posts in the right panel
- Message pin/unpin, copy permalink and toggle existing reactions
- Scrollback: bounded pagination of historical messages with deduplication and a 360-post ceiling
- Unsaved channel drafts retained while switching channels in the same app session

## Existing from v0.2

- Native Rust UI, dark 3-pane layout, team/channel navigation
- REST API chat, search, threads, editing and deleting
- WebSocket event subscription with polling fallback
- File transfers, thumbnails, user avatars, emoji reactions

## Still missing (not claiming full feature parity)

- Persistent or server-synchronized drafts, advanced composer and complete Markdown
- System notifications and tray, user profiles, native calls/screensharing, plugins and playbooks
- Advanced channel settings and membership management, full user statuses and typing
- Exact screenshot equivalence and performance benchmarks
- Full authorized server integration tests and security review

SSO is explicitly out of scope per user request.
