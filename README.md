# Mattermost Lite (Rust)

Experimental native low-memory Mattermost desktop client for Windows, built in Rust (egui/eframe). This is an early prototype, not an official Mattermost application.

## Features
- HTTPS REST API v4 login (password and optional MFA, or token)
- Channels and direct messages
- Read and send posts; reply in threads
- 8-second polling, no Electron

## Build
GitHub Actions `Windows build and tests` runs `cargo test --all-targets` and packages an MSVC x64 release executable. Download artifacts from the Actions run.

Caveats: does not yet support SSO, notifications, file downloads, calls, rich message formatting, or all Mattermost features. Do not enter company credentials into an unreviewed binary.

See `README_RU.md` for Russian-language notes.
