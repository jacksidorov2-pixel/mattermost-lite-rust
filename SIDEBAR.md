# Server sidebar categories (v0.6)

The native Rust sidebar now reads the same category ordering and channel assignments as the Mattermost server, including user-created and managed categories, via:

- GET /api/v4/users/{user_id}/teams/{team_id}/channels/categories

This uses the official OrderedSidebarCategories payload (categories and order), renders sections in the server order, and supports collapsing locally in the current app session.

On servers where the endpoint is inaccessible or unavailable, the existing favorite/channel/DM grouping remains as a fallback.

Known limitations:
- Collapsed/expanded state is synchronized via the official single-category PUT endpoint where permitted; older/restricted servers keep a session-local state and show an error.
- Creating, renaming and deleting user-owned custom categories are supported through official API endpoints; manual category sorting and cross-category drag-and-drop remain pending.
- Not pixel-identical to the official desktop app.
- Server and memory integration tests remain pending.
