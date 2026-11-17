# Mattermost Lite 0.12 — authentication, thread and emoji parity

**Branding**: FinTechRobot logo and purple mascot retrieved once from public fintech-robot.ru Tilda CDN. HTTPS without Mattermost tokens or login information; downloads are capped at 1 MB each. No files persist. A native fallback renders when CDN is unreachable. Obtain appropriate internal authorization to redistribute trademarked branding.

**Threads**: All main-channel posts with non-empty `root_id` are hidden, including pagination, bounded context fetch and UI fallback filtering. Search results for a reply open the root discussion, keeping root post in the channel. Search jump within the discussion is supported for loaded results.

**Emoji**: Standard Unicode emoji metadata and GitHub shortcodes via Rust emojis library. Picker supports categories and search. Custom emoji list is paginated (72/page), creator IDs come from Mattermost and names are resolved through authorized user endpoints, image previews are bounded to 64 textures, <=512px decode dimensions, uploads <=512KB PNG/JPEG/GIF, server-enforced permissions and creator-only delete UI. Custom images in the picker/gallery are still not perfectly inline inside Markdown; animated GIF playback and pixel-identical standard colored glyphs remain outstanding.

**Profiles**: Displays canonical `user.id` from Mattermost API, separate from username/email, copyable with one click.

**Security and performance**: No Electron, SSO, persisted tokens or disk credential storage. No credential sent to public asset CDN. No automatic remote image fetching from chat Markdown. No claims of server-integration compatibility or measured RAM beyond existing user's report; CI verifies Rust tests and compilation only.
