# Mattermost Lite v0.26 — personal sidebar category management

## Added
- Create a new personal category via the sidebar (official Mattermost POST endpoint).
- Custom category menu: rename or remove, with a separate deletion confirmation.
- Built-in/managed categories are not offered rename/delete operations.
- Before rename/delete, fetch the current category to check its type; renaming preserves server-current channel IDs and collapse state.
- On successful operation, re-query categories and show the result; API errors keep the input available for retry.
- Category name limits: 1–64 non-control Unicode characters (trimmed).
- Background worker executes network calls, leaving egui responsive.

## Limitations
- Custom categories are private to the user's Mattermost account; cannot share categories with everyone.
- Moving channels into categories and drag-and-drop ordering remain pending.
- Deleting a category does NOT delete its channels, but the server may relocate them.
- Requires endpoint availability/permissions (Mattermost 5.26+), with fallback grouping on older servers.
- Windows CI builds are not a substitute for a real-server integration test.
