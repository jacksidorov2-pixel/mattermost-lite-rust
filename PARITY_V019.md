# Mattermost Lite 0.19 — attachment and avatar reliability

This version addresses verified v0.18 problems:
1. The message renderer showed only a generic download button; now it renders the real Mattermost filename, MIME type and size from `GET /api/v4/files/{file_id}/info`.
2. Preview requests were sent for every attachment, including nonimages. The client now asks for a preview only when server file metadata indicates image/preview support, and falls back to `/thumbnail` when `/preview` is unavailable.
3. DM avatar placeholders used the first character of the Mattermost user ID. Now use the first Unicode character of the resolved name or a neutral question mark until the label is available.
4. The old avatar request set was capped for the whole session, so newly visited users could never receive a request. Failed network fetches now release slots; image retries are throttled, memory caches stay bounded, and file network work uses its own Rust thread.
5. Notifications were disabled by default and ignored any desktop notification error. Now enabled by default with explicit toggle, test button and visible API errors. Windows Focus Assist and notification settings still apply.
6. Bounded session history supports back and forward (Alt+Left / Alt+Right).

Scope limits: only HTTP(S) Mattermost endpoints from the connected server are fetched; images stay capped to 2 MiB encoded and 4096px dimension, cached at thumbnail resolution. The Windows binary is unsigned. These source-level changes must be tested on a real server; CI alone does not prove that avatars, previews and OS toast banners show on a particular workstation.
