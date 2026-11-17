# Mattermost Lite v0.13

## Added
- Server-backed resolution of unknown :custom_shortcodes: appearing in channel or discussion posts, using the authenticated Mattermost API and a background asset thread.
- Cached inline images for resolved corporate emoji in normal posts, gallery and reactions; does not access third-party image services.
- Animated GIF preview: decode in asset worker, at most 24 frames of at most 48×48 pixels, duration clamped to 80–1000 ms, no repaint scheduling unless the GIF is visible.
- Existing PNG and JPEG thumbnails remain supported, including fallback for single-frame GIFs.

## Limits and behavior
- Image download max 2 MiB; original dimensions max 512×512 for GIF previews.
- Max 10 GIF animations and 64 still textures cached; at most 96 inline names per session and 12 candidates per message.
- Animated preview can omit the end of GIFs longer than 24 frames. This is intentional to maintain small memory use.
- Fenced code blocks and inline code do not trigger remote emoji lookup.
- Mixed custom emoji + advanced Markdown may have imperfect formatting; ordinary Markdown without custom emoji is unchanged.
- No SSO; no Electron.

## Validation scope
Rust unit tests cover shortcode recognition, code-block skipping, unknown token preservation and malformed GIF handling. CI builds a Windows Release artifact. Live server tests and actual memory/CPU measurements are still needed.
