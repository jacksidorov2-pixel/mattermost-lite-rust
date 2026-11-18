# Mattermost Lite v0.23 — followed threads

## Implemented
- Loads followed threads in pages of 40, preserving server order.
- The window displays server total when supplied, a local count of unread followed threads, and a "only unread" filter.
- Next page is fetched only by explicit user action; no unbounded bulk fetching.
- Six pages / 240 followed threads maximum per session, to preserve lightweight RAM use.
- Thread IDs on repeated pages are deduplicated; late/stale pagination responses are ignored.
- Failed page loads keep previously rendered threads available and permit retry.
- Opening discussion, unfollowing and marking unread remain on the existing official Mattermost endpoints.

## Verification
Windows GitHub Actions: cargo test and cargo build --release. CI does not replace authorized-server testing.

## Known limits
- The filter works only over loaded pages, not the server-wide total.
- A fresh follow/unfollow or mark-unread resets pagination to the first page.
- Server total can be unknown on older Mattermost releases; pagination stops on a short page.
- No SSO, Electron, embedded web runtime, or persistent plaintext caches.
