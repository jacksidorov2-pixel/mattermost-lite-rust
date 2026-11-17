# Mattermost Lite v0.15 — Screenshot-based UX improvements

Observed in a user-supplied side-by-side screenshot: dense and tiny Rust UI, text-glyph placeholders in sidebar rather than user icons, jumpy multiple reactions, thread replies with no count in channel, and broken light theme.

## Implemented
- Deterministic grouping of server reaction metadata by emoji name in a sorted map. One 69×27 clickable chip per reaction, including custom GIF/PNG or colored vector artwork for 14 common reactions. Texture updates cannot resize or reorder individual badges.
- Read the official Mattermost post API fields `reply_count` and `last_reply_at`, show clickable `N ответов` summary and timestamp on root posts. The thread panel shows its currently loaded reply count; channels continue to exclude replies.
- Sidebar DM avatar thumbnails reuse existing server image cache (at most 48 requested avatars and 50 decoded textures) with status dots from the authenticated batch `POST /users/status/ids` endpoint. Refresh status no more frequently than every 75 seconds; cap at 48 DM peers/recent authors.
- A real alternative light palette: bright panel backgrounds, dark text, light highlights and a readable message composer; prior appearance used dark hardcoded panels while toggling egui colors.
- Date separators, width bounds and presence circles in message headers, initial zoom increased to 115%.

## Boundaries
- Popular reactions use built-in vector artwork; comprehensive full-color Unicode emoji and complex joined sequences still need a broader licensed artwork atlas.
- Desktop screenshot was used only to guide local code changes; no screenshot contents, domains, tokens or internal organization references were pushed to GitHub.
- No SSO. All new API calls use the already authenticated Mattermost host.
- Windows Rust CI validates compile/unit tests. Production server integration, UI accessibility verification and memory benchmarking remain to be done.
