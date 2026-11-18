# Mattermost Lite 0.31 — color emoji, @ mention, links and narrow-window compose

## User-reported problems addressed
- **Poor or monochrome emoji**: compile the complete raster PNG Twemoji asset set into the executable; use the same colored 36px cached icons in reaction chips, the native emoji picker and plain message text. The cache holds no more than 384 textures and decodes at most 24 new icons per frame. No emoji CDN or external requests are made.
- **Cannot mention a user**: typing a single @ shows channel participants; one-character and longer prefixes search the server. Clicking a suggestion inserts @username and a trailing space and works after the editor loses focus.
- **URLs not clickable**: HTTP/HTTPS URLs in ordinary posts are recognized as CommonMark autolinks and open through the Markdown renderer. Existing Markdown links, inline code and fenced code are preserved. Unsafe schemes and URLs containing credentials are not linkified.
- **Send button goes out of view**: place Send in its own row outside the wrapping formatting toolbar in both message and thread editors.

## Licensing
Twemoji artwork is CC BY 4.0; the copyright, upstream source, full license URL and transformation details appear in THIRD_PARTY_EMOJI.md. No font files are shipped or exported.

## Tests and limits
- Unit tests: emoji asset coverage, cache capacity, mentions beginning with @, completing a suggestion, plain URL to Markdown autolink, ignoring non-HTTP schemes and code.
- Windows CI compiles a release executable and packages artifacts; live server/autocomplete permission and small-window smoke tests require desktop testing.
- Full-color inline rendering inside complex multi-block Markdown remains incomplete. Native reactions, picker, and simple message text now use color PNGs.
