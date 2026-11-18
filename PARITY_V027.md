# Mattermost Lite v0.27 — move channels between sidebar categories

## New
- Right-click a public/private channel to move it from an existing category to any personal category or back to Channels.
- Backend fetches the latest OrderedSidebarCategories JSON and performs a single bulk PUT to minimize partial-state updates.
- No unsupported managed source category modifications; do not touch direct message channels in this first implementation.
- Category ordering is respected via server's "order" IDs, and all unknown category metadata remains intact (sorting options, etc.).
- Only the target and source channel_ids are modified, every unrelated category and channel assignment is preserved.
- Server confirms changes before UI refreshes. Error is shown without local optimistic mutation.

## Tests and limitations
- Pure payload tests validate move, server order, untouched JSON fields, missing category errors, managed source denial.
- Verify with authorized Mattermost server and a Windows machine. API permissions can restrict operations.
- Drag-and-drop and category manual ordering are future tasks.
