# Mattermost Lite — native Rust client for Windows

An experimental, lightweight, Mattermost-inspired native desktop application. All application UI and API logic is implemented in Rust with egui/eframe; there is no Electron/Chromium web runtime. This is an unofficial, incomplete alternative to Mattermost Desktop.

## v2 UI and API

- Mattermost-like header, team rail, channel sidebar, unread filter, and right-hand thread panel
- Team switching, session-local favorite channels, dark/light UI
- Channel & direct-message listing, read/send/reply in threads
- Global post search, edit/delete own posts, basic thumbs-up reactions
- Native file picker for upload and save, streaming file transfer
- MFA-capable password login or API-token login
- Limited Markdown rendering; bounded 60-post view per channel
- Background polling at 8s, unread refresh at 45s

## Build on GitHub
GitHub Actions runs cargo test on Windows, then builds an unsigned release executable and stores it under the Windows workflow run's Artifacts section. No Rust toolchain required on users' PCs.

See FEATURE_MATRIX.md for limitations, compatibility, and enterprise security notes. Code is experimental: CI compilation is not an end-to-end compatibility or performance test.
