# Mattermost Lite v0.11 — bookmarks and selected-text Markdown

## Channel bookmarks (Mattermost 9.5+)
- GET /api/v4/channels/{channel_id}/bookmarks, capped at 50 visible items per channel.
- POST /api/v4/channels/{channel_id}/bookmarks, link creation.
- PATCH /api/v4/channels/{channel_id}/bookmarks/{bookmark_id}, link changes.
- DELETE /api/v4/channels/{channel_id}/bookmarks/{bookmark_id}, with explicit confirmation.
- POST /api/v4/channels/{channel_id}/bookmarks/{bookmark_id}/sort_order, arrow-based order adjustment.
- Read existing file bookmarks through the existing authenticated file download dialog.
- Existing Boards bookmarks open by explicit click in the default web browser; **Boards is not implemented natively**.
- Link targets are restricted to HTTP(S), with embedded URL credentials and dangerous URL schemes rejected. No remote images are fetched by the bookmark UI.
- Unsupported server versions or insufficient permissions display errors in the bookmarks dialog only. Server permissions remain authoritative.

## Native Markdown text selection
- The Rust editor uses egui TextEditState selection character offsets, safe for Unicode and Cyrillic text.
- Bold (**), italic (*), strike-through (~~) and inline code (`) wrap selected text in place; applying the same style again removes the surrounding markers.
- Ctrl+B and Ctrl+I shortcuts are active while the editor has focus, in the channel or discussion composer.
- When no text is selected, the existing toolbar inserts a placeholder snippet.
- Links, lists and quotes remain snippet-based, not a complete rich-text editor.

## Still missing
Full rich-text visual editing, channel bookmark file creation, board editing, native calls/screen sharing, tray, plugin surfaces and live Mattermost server integration tests. No SSO. No hard-coded internal URLs, paths, account identifiers, corporate names or credentials.
