# Native Mattermost Lite — feature coverage (2026-11)

## Current planning snapshot — 2026-12-11 (main v0.75.0)
Canonical schedule: [ROADMAP.md](ROADMAP.md), issues #72–#77. Historical sections below describe prior implementations, not current live acceptance. Latest baseline CI run [48711110000](https://github.com/jacksidorov2-pixel/mattermost-lite-rust/actions/runs/48711110000) succeeded; Windows UI and live-server parity remain unverified.

| Area | Code / known gap | Acceptance target |
|---|---|---|
| Login, MFA, profiles, DPAPI sessions | Implemented; live validation pending | 0.78 / 0.89 |
| Tray | Implemented but user reports all controls inaccessible after window close | **0.76.0 #72 P0** |
| Notifications | Implemented in part; verify own AUMID, exact click-through, sound and privacy | 0.76.1 |
| Realtime and history | Implemented; reconnect, virtualized history and stable scroll pending | 0.77–0.78 |
| Channels, DMs, presence, sidebar | Implemented; visual/settings parity pending | 0.81 / 0.86 |
| Post actions and system posts | Implemented in part; hover/menu regression checks required | 0.82 |
| Composer, links, mentions | Partial rich-text/Markdown fidelity | 0.83 |
| Emoji, GIF, reactions | Partial fidelity; custom catalog exists | 0.84 |
| Themes, DPI and layout | Partial visual parity | 0.80–0.85 |
| Search | Native post and file search (0.74); pagination and UX remain | 0.86 |
| Forwarding | 0.75 bounded attachment copies and explicit consent; live permission checks pending | 0.87 |
| Threads, uploads, previews | Implemented in part; regression and richer media pending | 0.88 |
| User/desktop settings, drafts | Partial; local encrypted drafts and preferences exist | 0.89 |
| Calls / screen share | Not implemented natively | 0.90–0.92 |
| Interactive plugin messages | Partial slash-command support | 0.93 |
| Playbooks / Boards | Native support absent; server-dependent | 0.94–0.95 |
| Multi-server | Native tab/session parity pending | 0.96 |
| Security, updater, signing | Production readiness pending | 0.97–1.0 |
| SSO | Explicitly excluded | Out of scope |

This is a clean-room Rust implementation of the familiar Mattermost channel layout. It is not the official client and is not pixel-identical. No Electron/Chromium/embedded webview.

| Area | Current v0.55 status |
|---|---|
| Server login by username/password, optional MFA code, personal token | Branded FinTechRobot screen, official public mascot/logo with a native offline fallback |
| Team selection / user status menu | Implemented; presence and custom statuses (text/emoji/time limit) via server API |
| Quick switcher (Ctrl+K) | New modal with case-insensitive channel and DM search, basic subsequence matches, keyboard Up/Down/Enter/Esc, unread/favorite/recency ranking; searches the loaded current team's channels and DMs locally without server requests |
| Sidebar: channels, DMs, favorites, unread filter | v0.51: native drag/drop within editable categories, v0.50 sort mode selector and per-channel move up/down/to first/to last; preserving unrelated server fields; custom category management and cross-category channel moves remain supported |
| Chat posts and compose | v0.41: bounded previews of long posts, explicit full Markdown expansion; v0.40: compact contextual actions on hover; v0.39: optional Enter-to-send (legacy Ctrl+Enter default, Shift+Enter newline), Up in empty composer edits last own loaded post in current channel/thread; v0.38 grouped messages and bounded paging |
| Composer keyboard preferences | v0.39: per-device non-secret Enter-to-send setting in native Display settings; Ctrl+Enter always available; edit last own post on Up with channel/thread scoping and focused inline editor |
| Native Markdown selection formatting | Bold, italic, strikethrough and inline code wrap/unwarp selected text including Unicode; Ctrl+B and Ctrl+I; other toolbar items still insert snippets |
| Channel bookmarks | Server-backed list, link create/edit/delete, ordering, file download and board link in external browser; Mattermost 9.5+; no native Boards integration |
| Scheduled messages | Schedule posts/replies, list up to 80 per team, edit simple one-time text post and time via official PUT endpoint, cancel with confirmation. Server 10.3+ and availability dependent on server settings/license. |
| Thread replies in right panel | Thread replies filtered from channel timeline, reply search result opens matching thread |
| Followed threads and follow/unfollow | Server-backed pages of 40, incremental load up to 240, unread-only filter, open/unfollow/mark-unread; list is RAM-bounded |
| Search across channels | v0.43: native author, channel, on/after/before ISO date and has:files facets, validation and filter-only queries; server REST search, snippet highlights and channel labels. Dedicated file cards and cross-team picker remain absent |
| Edit / delete own messages | v0.40: compact hover-only inline controls, permanent Reactions/More menus with edit/delete as accessible menu items; legacy always-visible buttons are a local preference. Server permissions apply |
| Emoji reactions and counters | Complete Unicode/custom emoji selector; v0.48 adds reaction participants viewer through More menu with bounded profile lookups; color rendering limitations remain |
| Native Markdown rendering | v0.41: long posts render a safe plain-text teaser until expanded, full Markdown with clickable links on reveal; v0.37: color Unicode/custom emoji with bold/italic/strike in simple inline paragraphs; tables, links, lists and code remain rendered whole by CommonMark without fragment splitting |
| Unread counts | v0.38: numeric badge 1–99+ in both sidebar modes; mention counts red and preferred when present; API-based refresh, Alt+Shift+Down/Up navigation |
| Realtime WebSocket | Event stream, reconnect, REST resync and fallback polling; live-server integration test pending |
| Search people / 1:1 & group DMs | Implemented; server API | 
| Channel directory, join/leave and create channels | Implemented via Mattermost API; permission-dependent | 
| @mention autocomplete | Native user suggestions plus v0.49 channel-wide @channel/@here/@all suggestions; mass sends require explicit confirmation scoped to the exact channel and draft |
| Slash commands and integrations | v0.42: native execution via Mattermost user API, on-demand basic trigger autocomplete and ephemeral Markdown text. Integration dialogs, post-action controls and plugin-specific UI remain incomplete |
| Clipboard screenshot paste | v0.36: Ctrl+V and explicit button in channel/thread composer; off-thread PNG encode, bounded size, automatic temporary-file cleanup on unstage/send/logout/normal exit |
| Upload progress/cancellation | v0.35: streaming multipart byte-count progress in a global footer, cooperative cancellation before post creation, preservation of draft and staged file paths; disable cancellation during final publish request |
| File upload/download | Up to five attachments staged per channel/thread composer, sent as one message; v0.25 adds offline small-image previews for PNG/JPEG/WebP/GIF and sending indicator; authenticated downloads remain | 
| Image previews | v0.58: navigable full-image gallery for already loaded images in the current channel and open thread; Left/Right keys, previous/next buttons, bounded 96-item window, cached thumbnails/fallback; authenticated downloads remain |
| Post permalink, saved messages, pin/unpin | Implemented (server APIs) |
| Message reminders | v0.44: server-backed one-time reminder via current user/post API; quick presets and custom DST-safe local time, server-delivered DM, no background Lite timers or admin rights |
| Forward messages | v0.45: forward public posts to another same-team public channel using an authenticated sender-side permalink post with optional comment; original files/text are not duplicated; private/DM/GM excluded at UI and API levels |
| Priority and acknowledgements | v0.47: compose important/urgent root posts with optional acknowledgement; v0.48: inspect who acknowledged using bounded metadata snapshot and on-demand user IDs resolution |
| Channel member list, invites and user profiles | Profile displays copyable Mattermost user ID, roles/creator metadata where API permits; channel members and permission-controlled management | 
| Channel properties and desktop notifications | Native edit dialog with server authorization; user notification mode stored by channel |
| Search highlighting | Basic plain-text search-match highlights in bounded snippets; full Markdown-highlight fidelity is not yet implemented | 
| Jump to a specific search/saved post | Implemented with bounded before/after context and scrolling |
| Mark individual post unread | Implemented via server API |
| Desktop notifications | Native toasts contain sender/channel and optional bounded message excerpt; click-through when app runs, and privacy/mute setting persists locally |
| Encrypted local account storage, keychain, auto-login | Windows DPAPI session auto-restoration (v0.22), DPAPI-protected drafts; v0.30 non-secret local preferences are stored separately |
| SSO/Keycloak/SAML | Explicitly out of scope by user request |
| Calls, screen sharing, Boards, Playbooks | Not yet supported, would require dedicated native integrations |
| Enterprise and plugin-specific features | v0.42: executable slash commands from installed integrations; complex plugin UIs, interactive dialogs and advanced server-specific components not yet supported |

**Security**: Never deploy or enter organizational credentials into an unreviewed build. The client may differ from corporate security controls enforced by the official app. Validate the server's authentication and compliance settings before use.

**Memory**: No performance numbers are claimed. Measure idle and loaded process memory (private bytes / working set) on the target Windows machine, alongside the official client, and record them before optimization claims.

**Testing**: CI runs Rust tests and builds an unsigned Windows x64 binary; it does not prove connectivity to a production Mattermost instance.

## v0.13 inline emoji and GIF
- Custom emoji shortcodes in plain and simple Markdown text are resolved asynchronously and displayed as native thumbnail textures.
- Gallery and reactions use animated GIF previews with bounded decoding (24 frames, 48px thumbnails, at most 10 animated caches).
- Standard Unicode emoji continue rendering with Windows font coverage. Complex Markdown blocks still use full CommonMark and system glyphs; emoji search across all server pages and long GIF playback are not pixel-identical to desktop Mattermost.

## v0.14 font and icon parity
- Windows Segoe UI/Symbol/Emoji runtime font fallback using locally installed OS fonts; no fonts bundled.
- Critical icon-only toolbar actions use native vector drawing with no glyph dependencies.
- Standard shortcode reactions and catalog emoji use font-coverage checks and readable fallbacks.
- Client-wide UI zoom 80–160% (Ctrl++, Ctrl+-, Ctrl+0) and profile controls.
- Remaining: full-color emoji shaping in all Windows font versions, color emoji sequences pasted directly into messages, system tray, calls/screenshare, fully editable Boards/Playbooks.

## v0.15 visual and thread parity
- Fixed-size sorted reaction chips prevent jitter of multiple animated/static emoji and mark own reactions.
- Root post reply_count/last_reply_at drawn as clickable thread summary; discussion header also shows count of loaded replies.
- DMs show server avatars with live batched presence status dots. No organization-wide user enumeration; image and status caches remain bounded.
- Separate light/dark themes for panels and editor, improved message wrapping and date separators, default UI zoom 115%.
- Some popular reactions use colored vector art without Windows color-font support. Remaining thousands of Unicode emoji still depend on egui/system fonts or shortcode fallback.

## v0.16: private drafts and keyboard navigation
- Secure per-user Windows DPAPI encrypted drafts, scoped per Mattermost server+user.id, autosaved in a background Rust worker.
- Channel and thread drafts survive restarts; local drafts browser with navigation and explicit removal.
- Limits: max 48 saved drafts, 32 KiB each, up to 8 accounts; no plaintext fallback if encryption fails; no SSO or stored credentials.
- Ctrl+Tab / Ctrl+Shift+Tab channel cycling, Ctrl+J drafts browser, F1 shortcut reference.
- Still outstanding: true system tray/window minimize-to-tray, scheduled messages, integrated calls/screen share, plugin pages, Boards/Playbooks, comprehensive color emoji atlas and pixel-perfect formatting.

- Typing awareness: incoming Mattermost WebSocket typing messages scoped to current channel/thread, with 5-second expiry; outgoing lightweight typing events via REST POST /users/me/typing throttled to 4s and user opt-out; never sends draft text.

## v0.17 native tray
- Windows notification-area icon and native menu from the Rust tray-icon crate, created only once on the UI event loop.
- Close-to-tray (toggle per-session), explicit Hide, Show, Quit, Restore by left/double click, optional command-line --tray startup.
- Last desktop notification channel can be opened from tray without including message bodies or sender identity.
- Notifications toggle through tray menu, with existing per-channel/DND rules retained; draft persistence before hiding/exiting.
- Windows-only implementation; on unsupported OS or if tray initialization fails, normal visible-window behavior remains.
- Still missing: native Windows-toast click-through, persistent tray preference, voice/video calls and plugin parity.

## v0.19 attachment, avatar, notification and navigation improvements
- File cards use authenticated `/files/{file_id}/info` metadata (actual filename, MIME type and human-readable size). Previews are fetched only for previewable files; fallback to the thumbnail endpoint, cap 15 decoded thumbnails.
- File metadata and images use a dedicated background worker so absent user avatars do not indefinitely block file cards.
- DM fallback avatar uses first Unicode character of resolved display name; unknown names display ? instead of leaking a character from internal user IDs.
- Avatar fetching prioritizes active DM and recent post authors; negative results retry after 2 minutes and caching is bounded to 128 decoded textures.
- Windows alerts on by default, opt-out remains in toolbar/tray; diagnostic test via profile menu and visible error when the OS rejects a toast. No message content in OS notifications.
- Per-session back/forward navigation between channels with Alt+Left / Alt+Right, a max 32-item history.
- No SSO or corporate-specific server details. Desktop notification visibility, real-server previews, and memory must still be checked on a workstation.

## v0.20 — scheduled edits and unread navigation
- Scheduled messages from Mattermost 10.3+ can be edited from the pending-message list. A complete server-provided ScheduledPost is round-tripped on PUT so message properties and thread target remain intact.
- Editing is intentionally limited to own, one-time plain text scheduled messages (no attachments, recurrence or special post types). The server validates permissions and schedule bounds.
- The schedule editing form accepts the user's Windows-local date/time, rejects DST ambiguities, and displays API failures without closing or deleting the original post.
- Next/previous unread navigation uses existing API membership counters and team sidebar order, and does not force background history downloads.

## v0.21 — attachment composer
- Existing behavior attached a file by immediately creating a separate empty-text post. This is replaced with per-channel/thread queued paths, visible attachment chips and removal before sending.
- Multi-file picker and window drag/drop; file-only and text-plus-files messages supported.
- Single /files upload with multiple files, then single /posts containing all returned file IDs and typed message. No embedding file bytes in RAM or logging file paths.
- Reject over five files, duplicate paths, empty/non-regular files and any file above 200 MiB. The Mattermost server can set a stricter upload limit.
- On failed upload/post, keep local draft and staged paths for manual retry. On success, clear only an unchanged matching draft/attachment snapshot; switching channels mid-send does not wipe unrelated text.
- Staged file **paths are session-only**. They are intentionally excluded from encrypted persistent draft storage to avoid restoring stale file references or storing local paths.
- Drag-and-drop targets the active channel draft; the attach picker in a thread targets that thread.
- Visual pre-send image thumbnails work for staged images. Windows clipboard screenshot paste is supported in v0.36 (image-only clipboard).

## v0.22 — Windows desktop reliability
- Custom Windows AppUserModelID and Start Menu shortcut registered using native COM, notification delivery uses own ID rather than PowerShell. Windows Focus/Do Not Disturb and notification policy may still suppress banners.
- Tray show actions send viewport restore commands directly from native event callbacks, with periodic UI polling while hidden.
- Last-post timestamps, a 30-day recency filter and adjustable 10/20/40/100 DM display limit. Favorites/unreads/active conversation always included.
- Five-channel bounded cache (up to 120 posts per channel) immediately restores previously loaded messages when switching, then server refresh reconciles.
- In-place vector icons for private channel (lock) and group message (participants); public channel remains #.
- Separate MFA challenge when Mattermost reports MFA required, rather than always exposing a TOTP field.
- Windows DPAPI per-user encrypted session file for validated bearer tokens, automatic sign-in on restart and explicit session removal on logout. Password and OTP never persisted.
- Live Windows shell, server-specific MFA behavior and latency/RAM measurement still require integration testing.

## v0.23 — followed discussion pagination
- Fetches only 40 followed discussions per API request, on explicit request for more.
- Unread-only filtering uses server unread reply/mention counts on already loaded entries.
- Enforces 6-page (240 thread) session RAM limit, deduplicates repeated IDs and ignores stale page events.
- Refresh and follow/unfollow/update-unread reload page zero; no local or remote thread content is deleted.
- Actual account-specific server ordering and large-account pagination still need integration tests.

## v0.24 — server-synced sidebar collapse
- Expanding/collapsing Mattermost sidebar categories updates the current user's category on the server, preserving full channel IDs and order.
- Failed writes leave the local UI usable, show an error and do not silently erase the choice.
- Successful update removes the optimistic override; a different team's state is not applied to this team.
- Next steps: custom category create/rename/reorder and channel reorganization.

## v0.25 — staged image previews
- PNG, JPEG, WebP and GIF staged files display bounded local thumbnails before upload.
- A dedicated Rust background thread sniffs actual image format, rejects malformed or very large files, caps source image at 8 MiB and dimensions at 12 million pixels.
- Preview textures are limited to 12 small images (160×112 max); removed/sent files evict associated decoded textures.
- v0.35 adds a global byte-progress indicator and cancellation until the final server post step. Server acknowledgement and unsupported clipboard formats remain pending.
- Local file paths remain session-only; no disk thumbnail cache or local file contents are transmitted before clicking Send.

## v0.26 — custom sidebar categories
- Create new user-specific category via Mattermost official POST endpoint.
- Rename custom category using freshly fetched server state, preserving its current channel membership/order.
- Delete only custom categories, with confirmation. Never delete system or managed categories.
- On server error keep modal and show a readable error; refresh categories after successful changes.
- Channel assignment and ordering UI are pending; actual server privileges govern operations.

## v0.27 — move a channel into a personal category
- Right-click any public/private channel in a server-provided sidebar category and select a new destination among personal categories or default Channels.
- Fetch the latest ordered categories and send an atomic bulk category PUT, preserving unknown server properties and current category order.
- Reject attempts to move channels out of managed or unsupported categories, or to unknown destinations.
- Tests cover channel movement, unknown property preservation, order, missing categories and managed-source protection.
- Still pending: drag-and-drop rearrangement, custom category sort control and DM rearrangement.

## v0.28 — user-requested fixes
- DMs assigned to a user-created sidebar category stay visible regardless of the 10/20/40/100 recent DM limit; test covers ancient DMs and group chats.
- Click a message image to open a native large-image dialog. Original authenticated image is fetched on the file worker and resized to max 1200x900 with 12 MiB and 24 MP source limits; GIFs use a static frame.
- Windows notifications show the sender and a bounded plaintext excerpt by default, with a privacy toggle to hide text; no credentials or full messages are logged.
- While Lite is running, clicking an OS toast navigates to its original post/thread and restores the window from tray, using bounded notification waiter threads.
- Windows OS policy may suppress banners or activation; notifications after app exit require separate COM cold-start registration.

### v0.28 custom emoji reliability and color
- Emoji image requests now retire on success and failure, with retry cooldown instead of exhausted permanent queue slots.
- Image/GIF caches evict old entries instead of permanently rejecting uncached corporate emoji after the first several dozen.
- Corporate emoji referenced only in reactions are resolved and downloaded; gallery/picker render the same animated thumbnails used in messages.
- Additional popular standard emoji use native colored vector fallback icons. Rare and complex Unicode emoji still depend on OS/toolkit font color rendering.

## v0.29 — sidebar category order
- Personal category context menu has Move up / Move down controls.
- Official Mattermost GET categories + PUT categories/order, including all category IDs required by API.
- Only custom categories are movable; read server-current order before writing; never update channel membership during reorder.
- Pure tests for missing order entries, system category protection, boundaries and preserving input state.

### v0.29 composer and image viewing
- The full native emoji picker now inserts selected Unicode and corporate :shortcode: emoji into the selected channel/thread draft; stale picker context cannot alter another draft.
- Enlarged authenticated image preview supports 50%-400% zoom and direct download.

## v0.30 — persistent UI preferences
- Local per-user JSON preserves theme, DM recent count, notification display/privacy toggles, close-to-tray, typing status and UI zoom between launches.
- Maximum 4 KiB on read; invalid input falls back to defaults; only changed settings are written (debounced) and a final save happens on graceful exit.
- Preferences store no credentials, token, server URL, user IDs, message body or attachment paths; authentication and drafts remain DPAPI-protected separately.

## v0.31 — core UX bug fixes
- Native color Twemoji 17 assets bundled through twemoji-assets (CC BY 4.0; see THIRD_PARTY_EMOJI.md), with fixed-size emoji textures, a 384-item cache and 24 new textures per frame. Replaces low-fidelity vector reaction icons and inconsistent system emoji in the picker/reactions and simple messages.
- @-mention autocomplete starts at a single @, uses the active channel member list for empty prefix and server search for 1+ typed characters. Suggestions remain clickable when editor loses focus. Results are checked against current channel and query.
- Plain HTTP/HTTPS URLs in posts are made clickable through CommonMark autolinks without changing inline/fenced code or accepting javascript:/ftp: destinations.
- Send action moved to an independent right-aligned row outside wrapping toolbar so it remains visible in narrower windows and thread panels.
- Some complex Markdown with embedded emoji may still depend on font fallback until rich-text inline image composition is extended; other native Mattermost features remain separate work.

## v0.32 — requested functionality
- Automatic older-history pagination when scrolling upward near the top; viewport anchor, loading/end indicators, bounded 360-post historical reading window and explicit jump to latest. Periodic refresh is paused while browsing old messages to prevent jumps.
- Gray, smaller, centered Mattermost system events based on the server `type` field; no user avatar, reactions or post controls. Optional hide events.
- Preview recovery: 90-second cooldown retries, manual retry, visible attachment scheduling and server-original fallback for valid PNG/JPEG/GIF/WebP raster images up to 6 MiB.
- New user settings dialog: Profile, Notifications, Display, Sidebar, Desktop, Security. Additional local preferences for compact rendering, avatars, image preview, system event display and 24-hour timestamps; persisted across restarts.
- Full official settings parity remains open: server-managed advanced controls and enterprise/account-specific features have not been implemented or validated. See PARITY_V032.md.

## v0.33 — personal, no-admin Mattermost account settings
- Authenticated `/users/me` and `PUT /users/{my_id}/patch` for the user's own notification props (desktop/email/push), preserving unrelated server-managed keys in `notify_props`. Always re-fetch server state after save, report 403/unsupported endpoints without pretending success.
- Self-service profile editing (nickname and position) only; username, email, roles, passwords and admin configuration are not touched.
- Expanded per-channel notifications under the authenticated channel member: desktop, email, push, ignore @channel/@all/@here. Preserve other per-channel properties such as `mark_unread`; re-fetch after saving.
- Native Windows notifications respect the server's **global** desktop preference when the channel override is `default`, in addition to the local master toggle and DND.
- None of these changes require system-administration access or direct access to the host server: everything is from the account's regular authenticated REST session. Enterprise policy can reject a change; surface that rejection.
- Outstanding: full official client parity (per-user advanced push timings, reactions/emoji accessibility, unimplemented desktop features), plus live-server validation.

## v0.47 — priority-aware outgoing posts
- Root post composers offer normal/important/urgent and optional acknowledgements; urgent+ack enables persistent server notifications.
- Regular messages omit priority metadata. Ordinary send, attachments, errors and account auth continue through the same REST worker.
- Thread replies and slash/scheduled messages do not inherit priority; choices reset on channel switch or successful matching send, not after API failure.
- Real-server license/policy compatibility and Windows UI behavior still need verification. See PARITY_V047.md.

## v0.48 — participants for acknowledgements and reactions
- Click a post's acknowledgment count to view users and their server-supplied acknowledgment times; inspect reaction authors from its More menu.
- Native bounded viewer uses metadata already loaded in each post; the authenticated batch `/users/ids` resolves at most 64 unique visible participant IDs on demand, and never scans the organization.
- Limit displayed metadata entries to 80, preserve total count from metadata, allow profile opening and copying user ID; stale asynchronous results are ignored by request ID.
- Real-server permissions, paging beyond the metadata snapshot and Windows UX require validation. See PARITY_V048.md.

## v0.49 — mass mentions with an explicit send confirmation
- In public/private channel composers, native autocomplete suggests @channel, @here and @all beside individual users. DMs and group DMs do not offer mass mention suggestions.
- Detect standalone mass mentions (avoid email addresses and longer usernames) before an immediate send in a channel or thread, and ask for confirmation. Approval expires after the attempted send and is bound to the exact channel, root ID and message text.
- Changing or leaving the draft cancels the pending dialog; no server calls or new polling are involved until the actual message is sent.
- Conservative detection may warn on mentions included in quoted/code Markdown; scheduled messages have separate server-owned sending semantics. See PARITY_V049.md.

## v0.50 — sidebar sorting and channel order
- Category header menus expose server-owned sorting (manual, alphabetic, recent) for editable categories; the Direct Messages category supports alpha/recent only.
- Right-click channel or a DM in a personal category to move it up/down or to the top/bottom. The endpoint updates the user's sidebar, changes only the affected category to manual order and preserves all server-supplied properties and other categories.
- Sorting/reordering are disabled while the unread-only or name filter is active to avoid moving a hidden channel. Managed categories cannot be modified.
- API writes re-fetch the current category list and only update after server acceptance; errors do not change the local order. Added validation/tests for bounds, managed protections, unknown fields, sorting and category preservation.
- Drag-and-drop gestures, large-account UX testing and live server compatibility remain open; see PARITY_V050.md.

## v0.51 — native drag-and-drop ordering within categories
- Channel buttons in editable categories sense click-and-drag; hovering over a different row draws a minimal insertion line (before/after based on pointer Y) and release writes the change via the authenticated API.
- Payload includes current team and category; reordering works only within the SAME category, cannot cross into managed categories or arbitrary other teams, and stays disabled during search/unread filters.
- Server-current category data is fetched just before one POST-free user-owned bulk PUT; unrelated server properties are preserved and affected sorting becomes manual. No request is made while dragging or after a no-op.
- Context-menu ordering remains as an accessible fallback. Cross-category drag/drop, multiselection and Windows visual tests remain pending. See PARITY_V051.md.

### v0.51 sidebar sort rendering refinement
- The native sidebar renders alpha/recent sorting from category mode and currently loaded channel names/last_post_at; for equal recency timestamps it preserves server-stored relative order. Empty server mode follows Mattermost defaults (Channels: alpha, DMs: recent).
- To avoid changing a list whose visual order differs from its stored manual channel_ids, drag and per-row manual ordering controls require explicit Manual sorting. No extra server polling or persistent memory.

## v0.52 — composer Enter, hover toolbar and layout fixes
- Enter sends by default (Shift+Enter newline; Ctrl+Enter supported); migrate the old default-off persisted preference once, preserve explicit opt-out in new settings.
- Message toolbar (reaction, reply and More) appears as a floating control only on hovered posts, without a permanently allocated row.
- Channel and thread composers anchor to the bottom and history uses remaining height, removing fixed 208/218px dead space.
- Hide oversized-draft warning under composer and success toast for restored drafts. Temporary neutral notifications appear near top right; bottom panel is reserved for active file uploads.
- Windows GUI verification required. See PARITY_V052.md.

## v0.53: Cross-channel forwarding
- Explicitly confirmed text forwarding from public/private channels or DMs to any other joined channel or DM, including across teams. Source and destination are authenticated; user permissions enforced by server. Full text is quoted, attachments are not copied, and recipients are warned in the confirmation step.

### v0.53 — Markdown editor correction
- Formatting commands use Unicode-safe character offsets and selection state; formatting inserts at caret instead of appending at end. Links use selected text as label; list/quote can transform the selected lines.
- Toolbar operations restore focus to the editor; no background processing, network calls or extra cached text.

## v0.54 — Markdown preview and editing tools
- New post and thread composers offer opt-in bounded Markdown preview (160px) using the same renderer as posted messages.
- Edit-existing-post provides formatting B/I/strike/code/list/quote/link, selection-aware commands and preview. Enter saves edits if Enter-to-send is enabled; Shift+Enter adds a newline, Ctrl+Enter always saves.
- No background requests or additional persistent caches.

## v0.55 — native official theme compatibility
- Read authenticated Mattermost user preferences under category `theme`, select per-team preference over global preference and preserve safe fallback when absent. No administrative API access.
- Named upstream palettes Denim, Sapphire, Quartz, Indigo, Onyx plus custom color JSON for sidebar, center surface, button, link, message separator.
- Mixed themes (dark sidebar/light center) have independent foreground colors. Native rendering uses the theme across panels, compact editor and windows; sidebar default width 264px matches the official CSS baseline.
- Local display selector offers match-server/default/presets/legacy; no Electron, embedded browser, or theme network polling.
- See PARITY_UPSTREAM.md for remaining feature and visual differences.

## v0.56 — server-informed new message divider
- A channel visit snapshots the server's `last_viewed_at` and unread counters before the REST view call; post history renders a **New messages** line before the first newer root post (never thread-only or system events).
- On opening an unread channel, the first visible unread row is scrolled into view once. Already-read channels, thread panels and invalid/unknown timestamps do not show an invented marker. No new polling/caches.

## v0.57 — upstream sidebar interactions
- Compare against official `webapp/channels/src/components/sidebar/sidebar_category_header.tsx` and `sidebar/sidebar.tsx`.
- Native drag-and-drop now supports editable categories within the same team, inserting before/after a channel or at the end via category header, including empty/closed categories; re-fetches server-side category assignment before committing.
- Managed/Favorites categories and cross-team drops remain protected. Existing in-category ordering and mouse-free context-menu moves remain available.

### v0.57 native sidebar density
- Move saved posts, drafts, scheduled posts, followed threads and DM recency limit into a single keyboard-accessible overflow menu; simplify the fixed rows above the actual channel list. Existing API and shortcuts are unchanged.

### v0.57 channel header layout
- Compare against upstream `components/channel_header/channel_header.tsx`: keep title/favorite left, tools aligned right, hide wide-only pin/bookmark icons in narrow split pane while keeping them in overflow. No loss of functionality or extra network calls.

## v0.73 — Search result attachments (implementation; Windows validation pending)

- Search, saved and pinned message results display file name, size and an explicit authenticated download action using existing file metadata and download commands.
- Per-message display cap: eight unique file IDs; visible cards request metadata within the existing shared 24-request limit and 100-entry cache. No new dependencies, persistent file index, automatic full-file download or additional poller.
- New search clears previous result cards; unavailable selected current-channel/author scopes fail closed rather than silently broadening the query.
- Dedicated filename/content search is not implemented. Unit regression test added; manual Windows and live-server verification pending.

## v0.74 — Dedicated server file search (Windows validation pending)

- Native file mode and search-result tabs use Mattermost's authenticated JSON file search endpoint: current/explicit channel team (server 5.34+) or all user teams (10.2+). There is no implicit cross-team fallback after an error.
- Literal extension filter `ext:` plus existing author/channel/date facets; server-side filename and indexed-content matching; capped at 60 ordered unique live file metadata results and an 8 MiB server-response limit. No persistent index, automatic attachment-content downloads, new dependencies or polling.
- File result cards display name, size, extension, available channel label/date, download and source-post navigation. Navigation re-reads the source post and verifies its attachment relationship; replies use the thread view.
- Correlated request IDs discard outdated message/file searches on panel close, mode replacement and logout. Search-specific failures do not unlock unrelated requests. Search result metadata is cleared on close/logout.
- Added five regression tests for request correlation, facet prefixes, extension validation, and ordered, bounded file results. Not compiled or tested against a live server in this session. File-search availability/content extraction and paging are server-dependent; only the first page is implemented.

## v0.75 — Forward attachment copies (Windows validation pending)

- Explicit recipient selection among known memberships, distinguish conversation type/team, reset consent on recipient, attachment option or comment change. Full source text and edit timestamp/file ID snapshot verified before transfer; optional file-only forwarding.
- Authenticated source/target membership checks, metadata preflight, up to 5 files and 200 MiB aggregate, filename validation, bounded streaming into anonymous temporary files, multipart upload of new copies and a single post. Original file IDs never reused; local handles close on success or error. Server-side orphaned uploads may remain if publication fails; no automatic retry.
- Four unit tests added for consent, source changes, file bounds/names and returned IDs. No new dependency. Live server and Windows compilation still pending. Forwarding blocks the existing worker while transferring; no progress/cancellation beyond busy indication in this slice.

## v0.76.0 — Windows tray lifecycle (#72)

- Native HWND show/hide, dedicated Win32 tray/message/timer thread; left click restores, context menu remains independent of rendering, bounded action mailbox prioritizes Quit. Hidden passes process events/drafts without constructing chat widgets. One-second native wake, direct restore; startup and registration failure leave window visible. Explorer recreation handled by tray-icon; actual Explorer/sleep recovery still requires manual QA.
- Session-local named mutex and auto-reset activation event: second process activates existing window instead of starting another client; no data passed. Startup link only current user and explicit opt-in; persisted start-in-tray preference, existing --tray CLI preserved. Existing draft/session persistence unchanged.
- Upstream eframe 0.31.1 issue #5229, fixed in newer upstream #7905; deliberately avoid broad GUI dependency migration. Windows kernel object, mailbox and native HWND hide/restore smoke tests; overflow icon registration probe uses NIM_MODIFY fallback. Actual shell behavior, focus restrictions and 100 real Mattermost Lite UI cycles not yet verified.

## v0.76.1 — native Windows notifications (#73)
- Direct WinRT ToastGeneric under registered AUMID, no PowerShell or per-toast waiter. One worker, queue 16, up to 12 retained native toasts (15-minute in-process activation window), scoped to current session. Native activation targets exact post/reply; last-alert menu uses same target. Click-through while app is running; cold-start activation not implemented.
- Respect Mattermost account/channel desktop rules and DND, Windows notification setting and OS focus assist; no custom audio bypass. Current-channel posts can notify when unfocused/hidden; suppress visible thread, own/system posts, duplicates and bursts. Privacy-off hides author, channel, body; new defaults are private. Existing explicit preview preference respected. Sound on/off and unread/mention tray badge; no taskbar overlay. OS history cleanup is best effort. Interactive acceptance and RAM/CPU pending.
