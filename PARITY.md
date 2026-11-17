# Mattermost Lite — screenshot parity and resource strategy

## Implemented in the current feature branch
- Dark three-panel layout inspired by the user-provided Mattermost screenshot: compact workspace bar, channels sidebar, conversation and threads.
- 8-second REST polling fallback and WebSocket change notifications.
- User avatar images and server-side attachment previews (when available), using a separate bounded asset worker.
- Bound image downloads to 2 MiB each, reject extreme dimensions, display thumbnails up to 320px and avatars up to 40px.
- Limit cached avatars to 50 and cached previews to 15 per running session.
- Correct unread calculation using channel total messages minus read count (server dependent).

## Not yet at 1:1 parity
Full official Rich Text/Markdown formatting, enterprise authentication, profile and status menus, reactions browser, calls, Boards/Playbooks, presence, desktop notifications, custom emoji, complete search experience, and screenshot regression tests remain missing.

## Validation
GitHub CI verifies build and unit tests. Actual Mattermost connection, user-data safety, memory usage and pixel comparison require separate runtime validation. No claim is made of production parity.
