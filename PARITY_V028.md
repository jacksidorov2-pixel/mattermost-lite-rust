# Mattermost Lite 0.28 — user-requested UX fixes

- User-created sidebar categories exempt their DMs and group chats from recent-DM cutoffs.
- A click on image thumbnails opens a larger dialog. Native background download of the image uses the authenticated Mattermost API and strict size/pixel limits.
- Notifications include sender/channel and shortened message. Users can hide text to avoid exposure on lock screen.
- Windows toast click while the app is running navigates to that specific post or reply and restores the window; no new Electron/webview.
- Tests: group-assigned DMs survive recent filter, original image decode bounds, WebSocket post context, notification text.
- Known limits: Windows OS policy controls banner visibility; click after complete app exit requires COM cold-start registration. Real-server Windows smoke test is required.
