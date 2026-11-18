# Mattermost Lite 0.24 — sidebar category state

- Clicking a category chevron immediately expands/collapses the sidebar section.
- The worker sends the current category fields including existing channel IDs unchanged to Mattermost's official single-category update endpoint.
- On server acknowledgement the optimistic local state is reconciled with the category model.
- On error, the user can keep working with a local override; an error is visible and no channel or category is deleted.
- Refreshing the categories for the same team preserves pending local overrides; switching teams discards stale ones.
- A unit test checks that a collapsed-state request retains category type and exact channel assignments.

## Still pending
Creating, renaming, deleting and drag-and-drop ordering custom categories; Windows and authorized-server integration testing.

No SSO or Electron; native Rust worker keeps network I/O off the UI thread.
