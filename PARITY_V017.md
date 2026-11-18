# Mattermost Lite v0.17: Windows system tray

## Goal and implementation
A native notification-area icon with no Chromium/Electron process. Uses tray-icon 0.21.3 only for Windows, with a locally generated 32×32 RGBA icon (no font, branded image, external download or network request).

The tray menu provides:
- Open/restore window by left click, double click, or menu.
- Hide/minimize into the tray, with close-to-tray enabled by default when the icon initializes successfully.
- Open the channel of the last *shown desktop notification*, if connected.
- Toggle local desktop notifications.
- Fully quit Mattermost Lite.

The original Mattermost WebSocket worker stays alive when the viewport is hidden. UI repaint polling becomes slower while hidden (2 s), and clicking the tray icon explicitly requests a repaint. The application only hides after tray creation succeeds. On non-Windows builds or tray failure, standard window closing still works.

Use the optional `--tray` command-line flag for starting in the notification area. This does **not** install an auto-start entry or change Windows startup settings.

## Security and resources
- Tray menu has no usernames, tokens, message bodies, corporate URLs or internal account data.
- The last-alert navigation stores only the channel ID and clears it on account disconnect.
- Tray events go through a capped 32-element sync channel; at most 16 events are handled per frame.
- Icon data is generated in memory (4 KiB) and does not ship font files.
- Existing DPAPI-encrypted drafts are autosaved before hide/quit.
- No SSO or other external process.

## Validation and limitations
Windows CI and release build are required. Manual verification of Explorer tray behavior, taskbar interactions, DPI scaling, toast delivery while hidden, and RAM on an actual machine remains necessary. Clicking a Windows notification toast itself does not yet navigate directly: use the tray menu's "last notification" action.
