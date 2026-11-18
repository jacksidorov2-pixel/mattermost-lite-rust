# Mattermost Lite 0.32 — scroll history, system event rendering, reliable previews and settings

## Changes
- **History on scroll**: scrolling upward near the top of a conversation automatically requests another page. Requests are deduplicated until the worker responds. A loading indicator and an end-of-history indicator remain visible; an optional manual button is retained for keyboard and accessibility.
- **Viewport preservation**: the previously earliest visible message is used as a scroll anchor after older messages arrive, avoiding an abrupt jump.
- **Bounded long-term browsing**: the worker retains a window of no more than 360 posts, dropping newer posts when paging backward. The automatic recent-message refresh does not displace a user reading old posts. The "Back to latest" button resets the channel to current messages.
- **API pagination**: a page with thread replies but no channel-root messages no longer incorrectly signals that history is exhausted; the worker skips up to four such pages in one request and protects against unbounded server paging.
- **System messages**: detects the Mattermost `type: system_*` field and renders events such as join/leave/add/remove and channel updates as small, gray centered text without an avatar or message controls. Can be hidden in user preferences.
- **Image previews**: when Mattermost does not supply a preview or thumbnail, attempt the original file for supported raster formats only; protect RAM with a 6 MiB byte cap and 24 MP pixel limit. Decode off the UI thread and send only a <=320x240 pixel thumbnail to egui, including for 5000px-wide phone photos. Visible cards can retry after a 90-second cooldown and provide a manual retry button, rather than failing permanently.
- **Settings hub**: sections for Profile, Notifications, Display, Sidebar, Desktop and Security. Functional controls for theme, zoom, compact mode, avatars, image previews, system events, 12h/24h time display, DM list limit, unread filter, notification privacy, tray and session disconnect. Local persistent options are backward-compatible with previous JSON preference files.

## Boundaries
This is a **native functional subset of the official Mattermost settings**, not yet a complete copy. Server-controlled email/mobile notifications, team-wide policies, SSO/identity, custom themes, per-category advanced options and enterprise settings are not represented as editable controls unless the client can support the actual API. The client does not alter or bypass server policies.

## Windows acceptance tests
1. On a channel with 200+ messages, scroll upward several times. Confirm older history loads automatically, without duplicate requests or jumping to the bottom. Use "Back to latest".
2. Scroll across a channel containing many thread replies and ensure history does not stop at reply-only pages.
3. Open channels with users added/removed. System events should appear muted without author avatars or action bars.
4. Open messages with many images, including recent large JPEG/PNG files missing server thumbnails. Verify visible previews load, and use "Retry preview" after an error.
5. Change user settings in all sections, quit fully, reopen, check persistence and compare with the official client's available settings.

## Tests
- Unit tests cover differentiating server post types, readable fallback system descriptions, raster image detection, historical deduplication and the 360-message memory window.
- Windows CI compiles, runs tests, packages the unsigned Windows x64 executable and SHA-256.
- CI does not replace live deployment tests on your Mattermost server or measurements of RAM consumption.
