# Mattermost Lite v0.20 — editing scheduled posts and unread navigation

## Server-backed edit
The client now supports `PUT /api/v4/posts/schedule/{scheduled_post_id}` (minimum Mattermost 10.3, server feature and permission dependent). The pending post's text and timestamp can be changed without cancelling and recreating the scheduled post.

Safety conditions:
- Only the current user's **one-time text** scheduled messages are editable. Entries containing file IDs, recurrence or nonstandard post types have no edit button.
- The full ScheduledPost returned by the server is serialized back for the update with unknown fields preserved via `#[serde(flatten)]`; only `message` and `scheduled_at` change.
- The channel ID, thread root ID, post ID, user ID and original properties remain unchanged. Invalid IDs and dates are rejected before the HTTP call. The server enforces create-post permissions.
- Timestamp input is parsed in local time and DST ambiguity is rejected. Time must be at least 60 seconds and no more than one year ahead.
- A network error retains the editing dialog and its text. On success the queue refreshes; no new draft is deleted or overwritten.

## Navigate unread
A next-unread button and `Alt+Shift+Down/Up` shortcuts select the next/previous unread channel using Mattermost-reported channel message/mention counters. The scan uses the current team and category order with wrap-around, and no extra REST call or background content fetching. Empty selection displays a concise notice.

## Remaining
- Scheduled attachments and weekly recurring schedule editing
- Complete scheduled post message metadata UI (e.g. priority)
- Live server integration and Windows manual testing
- Toast click-through, calls/screenshare, native Boards, Playbooks and plugins
- Full accessibility, video, emoji/color shaping and measured RAM benchmarking

No SSO or hardcoded corporate addresses. This is a native Rust client, not the official Mattermost app.
