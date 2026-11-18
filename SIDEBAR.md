# Server sidebar categories (v0.6)

The native Rust sidebar now reads the same category ordering and channel assignments as the Mattermost server, including user-created and managed categories, via:

- GET /api/v4/users/{user_id}/teams/{team_id}/channels/categories

This uses the official OrderedSidebarCategories payload (categories and order), renders sections in the server order, and supports collapsing locally in the current app session.

On servers where the endpoint is inaccessible or unavailable, the existing favorite/channel/DM grouping remains as a fallback.

Known limitations:
- Collapsed/expanded state is synchronized via the official single-category PUT endpoint where permitted; older/restricted servers keep a session-local state and show an error.
- Create, rename and delete user-owned custom categories; move public/private channels via their right-click context menu. Manual category sorting and drag-and-drop remain pending.
- Not pixel-identical to the official desktop app.
- Server and memory integration tests remain pending.

## v0.29
Personal custom categories can now move up/down in the sidebar using the category menu, synchronized with the user's server category order. Channel order within categories still requires additional UI work.
