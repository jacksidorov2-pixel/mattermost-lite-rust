# Mattermost Lite v0.9: unread states and message composer

This version adds official Mattermost v4 API operations:
- POST /api/v4/users/{user_id}/posts/{post_id}/set_unread
- POST /api/v4/users/{user_id}/teams/{team_id}/threads/{thread_id}/set_unread/{post_id}

Use the post's overflow menu to mark its channel unread from that message. Followed discussion browser has a Mark Unread action; the server determines the unread state and user permissions.

Reactions can now be entered by emoji shortname (including server custom emoji). Names are validated as ASCII letters/digits/underscore/hyphen/plus, maximum 64 characters, to avoid path injection.

The native composer has working B, I, S, inline code, list, quote and link buttons. These insert Markdown snippets at the draft end, **not** as selection-aware rich-text editing yet.

Memory constraints unchanged: bounded timeline, thumbnails/avatars and followed thread list. No SSO, no Electron, no embedded browser engine.

Remaining: selection-based rich editor, complete emoji discovery, custom mention highlighting, native calls/screensharing, plugins/Boards/Playbooks, Windows tray, memory and real-server integration tests.
