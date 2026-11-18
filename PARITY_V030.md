# Mattermost Lite v0.30 — settings preserved across launches

The native client now remembers non-secret per-user UI settings: dark/light theme, recent DM limit (10/20/40/100), Windows notifications enabled, optional message previews in Windows notifications, close-to-tray behavior, whether typing indicator is sent, and 80–160% UI zoom.

## Privacy and storage
A small per-Windows-user JSON file is stored in the profile's APPDATA directory. It stores no auth token, password, server URL, user ID, message content or attachment path. The pre-existing Windows DPAPI stores for authentication and drafts are unchanged.

The loader reads at most 4 KiB. Malformed files are ignored with safe defaults. Invalid DM limits and zoom values are normalized. Preferences are saved only on change after a three-second scan interval, plus on normal app exit. Writes use a temporary sibling file and rename.

## Acceptance check
Change the theme, select 40 recent DMs, turn message previews off, set UI zoom to 125%, disable close-to-tray and disable typing status. Quit fully and relaunch. All controls should retain the selected values. Corrupting the JSON file should result in defaults without preventing login.

## Remaining work
Clipboard image paste, upload byte-progress/cancellation, complete color emoji rendering, real-world RAM profiling and Windows toast cold-start activation still require dedicated implementation/testing.
