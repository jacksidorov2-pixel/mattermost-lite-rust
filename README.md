# Mattermost Lite — native Rust client for Windows

**Development roadmap:** [ROADMAP.md](ROADMAP.md) · [Feature matrix](FEATURE_MATRIX.md) · [Upstream parity](PARITY_UPSTREAM.md). Current baseline v0.75.0; next priority: Windows tray fix v0.76.0 (#72). Documentation and CI success do not establish live parity.

An experimental, lightweight, Mattermost-inspired native desktop application. All application UI and API logic is implemented in Rust with egui/eframe; there is no Electron/Chromium web runtime. This is an unofficial, incomplete alternative to Mattermost Desktop.

## v2 UI and API

- Mattermost-like header, team rail, channel sidebar, unread filter, and right-hand thread panel
- Team switching, session-local favorite channels, dark/light UI
- Channel & direct-message listing, read/send/reply in threads
- Global post search, edit/delete own posts, emoji reactions and counters
- Native file picker for upload and save, streaming file transfer
- Image preview and avatar fetching with bounded memory use
- Real-time WebSocket notifications with REST fallback polling
- MFA-capable password login or API-token login
- Native CommonMark rendering and keyboard shortcuts; bounded history paging
- Background WebSocket updates, polling fallback and opt-in generic OS notifications (no message previews)

## Scope
The screenshot-inspired dark layout and the main message workflow are implemented natively in Rust. This is not a pixel-identical reproduction and cannot yet replace enterprise features such as Calls, Playbooks, Boards, SSO, system notifications, or all plugin views. Functionality must be tested on an authorized nonproduction Mattermost server.

## Build on GitHub
GitHub Actions runs cargo test on Windows, then builds an unsigned release executable and stores it under the Windows workflow run's Artifacts section. No Rust toolchain required on users' PCs.

See FEATURE_MATRIX.md for limitations, compatibility, and enterprise security notes. Code is experimental: CI compilation is not an end-to-end compatibility or performance test.
