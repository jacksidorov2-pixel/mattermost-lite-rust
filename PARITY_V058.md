# Mattermost Lite v0.58 — native attachment image gallery

Reference: upstream Mattermost webapp post attachment lightbox/gallery behavior.
No webview, no extra server privileges and no unrestricted media search.

- Full-image viewer now includes Previous/Next, Left/Right arrow navigation and an in-view counter for images from the current loaded channel and open thread.
- The index uses only already loaded post file IDs and their known raster image metadata. Other channels, closed threads, deleted posts and system events are excluded; duplicate image IDs are collapsed.
- The current selection remains navigable when its file metadata has been evicted. The gallery keeps at most 96 image IDs around the selected image, preserving RAM limits.
- Existing original-image requests, download button, zoom and preview fallback are unchanged. The viewer loads only one original texture at a time; advancing releases the old one.
- Escape closes the viewer. File names and gallery count intentionally do not enumerate files the user cannot already see.

## QA required on Windows

1. Open a PNG/JPEG/GIF/WebP preview, navigate with both buttons and arrow keys; verify wrapping and image zoom reset.
2. Verify thread attachments appear only for the active thread; switching threads/channels cannot reveal attachments from earlier contexts.
3. Check duplicate files, deleted/system messages, metadata missing for selected file, unavailable original fallback, and image download.
4. Open image galleries in an active DM and a private channel with ordinary user permissions.
5. Check CI cargo tests and release; measure private bytes while navigating many images. Real-server compatibility remains unverified.
