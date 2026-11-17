# Validation

This repository is an experimental prototype.

## CI requirements
- Run `cargo test --all-targets` on Windows.
- Build `cargo build --release --target x86_64-pc-windows-msvc`.
- Publish an EXE artifact and SHA-256 checksum.

## Known limitations
- No automated end-to-end login tests, no Mattermost server integration test.
- No memory-use measurements.
- Missing WebSocket, SSO, notifications, attachment access, rich text, calls.
- This is not a production-hardened corporate client.

Never claim CI success without observing an actual green workflow run.
