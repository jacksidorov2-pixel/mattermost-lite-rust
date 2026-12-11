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

## Full development and release cycle (restored)
- Pull requests to main: run Windows unit tests and release compilation, package and upload an artifact without publishing releases or granting write permissions.
- Push/merge to main: rerun tests and compilation, verify ZIP checksum, create versioned GitHub Release only after successful build. Manual workflow dispatch remains available. A published version is immutable; increment Cargo.toml before the next release.
- ZIP includes EXE, SHA256SUMS.txt, BUILD_COMMIT.txt and generated Cargo.lock. ZIP-SHA256.txt is a separate release asset. Retain Actions artifacts 14 days; release assets are not subject to Actions expiration.
- Never declare a release complete until the actual run is successful, the release points to the built commit, and both assets exist. If CI is blocked by billing/runner permissions, report that rather than marking it complete.
- Manual live QA remains required for authenticated Mattermost actions, Windows UI and RAM; a green CI is not evidence of those checks.

## v0.76 — tray acceptance (#72)
Automated: mailbox ordering, 100 simulated hide/show action pairs, 100 actual native HWND hide/async-show cycles on a test window (not an eframe/Explorer end-to-end test), quit under saturation, second-instance kernel activation and preference roundtrip. Manual interactive Windows acceptance is still required: close to tray; left/right/double click; Show, Hide, Toggle, last alert, Quit; 100 actual cycles; second launch while hidden/visible; Explorer restart and sleep/resume; startup shortcut enable/disable, startup before Explorer, preference migration, drafts/session preservation, working set/private bytes/CPU. If shell icon registration fails, window must remain reachable. Verify with a test Mattermost account and no secrets in logs. No UI success claim from unit tests alone.

## v0.76.1 notifications acceptance
Automated: XML escaping/sound/privacy, Windows XML load smoke, exact target validation, foreground/thread gating, dedup and bounded history, badge count packing, system posts, preference migration. Manual: check identity in Windows Settings/Notification Center; foreground/hidden and thread click, test notification, exact last-alert jump, sound on/off, DND, muted channels, Windows Focus Assist, logout/account switch, stale callbacks, overflow icon and badge reset. Verify current channel while hidden, sleep/reconnect, no private text when previews off; no claim of actual OS display or memory measurement from tests alone.
