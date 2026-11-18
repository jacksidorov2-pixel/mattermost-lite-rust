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

## v0.25 — manual Windows upload preview acceptance
1. Add local PNG, JPEG, WebP and GIF by multi-picker and drag-drop; verify thumbnails render before sending, and no post is created yet.
2. Remove an attachment and switch channels/threads; preview must not leak into another draft.
3. Attach a damaged image or large image (over 8 MiB); name/size remain visible and sending is still allowed up to the existing 200 MiB file policy.
4. Send image + text as one post and verify preview cache clears, no duplicate empty posts.
5. During upload verify the indeterminate spinner; confirm failure keeps staged paths and text, then retry.
6. Compare process working-set RAM with the official client, and verify offline previews never contact Mattermost before Send.
