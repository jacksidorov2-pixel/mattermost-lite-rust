# Mattermost Lite v0.25 — staged file image previews

## New
- Thumbnail preview for local PNG, JPG/JPEG, WebP and GIF attachments in channel and thread drafts.
- File selection and drag-drop both use the same preview queue; previewing never uploads.
- Worker thread decodes image files, so I/O and image processing are off the UI paint path.
- File-size cap 8 MiB for previews; maximum 12 million source pixels and 160×112 thumbnails.
- Limit of eight pending thumbnail tasks and twelve decoded preview textures.
- Damaged or oversized images show their original filename and size, and remain attachable.
- Removed or sent file thumbnails are purged without leaking local file paths to disk.
- Indeterminate sending feedback is shown for staged uploads; it is not a byte-accurate progress meter.

## Tests
- Allowed filename extensions are case-insensitive and restricted to images.
- PNG preview decodes and is resized within bounds.
- Invalid image contents and oversized files fail without crashing.
- Windows CI must run cargo test --all-targets and release build.

## Pending
- Real upload progress percentage, upload cancellation, clipboard image pasting.
- Authorized Mattermost server integration testing and memory profile on target Windows x64.
