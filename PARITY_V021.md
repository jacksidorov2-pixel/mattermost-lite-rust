# Mattermost Lite v0.21 — attachments that behave like the original composer

## Changed behavior
The previous client uploaded each attached or dropped file immediately as a separate empty message. Now file selection and drag-and-drop stage the paths in the current channel composer. The thread attachment button stages paths in the active thread.

Users may add up to 5 files, inspect filenames and sizes, remove individual items, and send files alongside text or without text. One server upload request creates the file IDs, then a single post carries the message and all attachment IDs.

## Reliability and memory
- Multipart file uploads use streaming I/O; bytes are not kept in the egui state.
- Validation checks regular files, nonzero size, unique paths, max 200 MiB each, max five files per post.
- The server may reject a smaller or unsupported upload; the response is displayed and draft remains unchanged.
- Worker completion carries the channel/thread ID and original message/path snapshot. A changed or switched draft is not wiped by an outdated success event.
- Files waiting in the editor are session-only, never written to the DPAPI encrypted text-draft file. Re-select files after restarting.
- No corporate-specific file paths, token, host names or customer information is embedded in the repository.
- Drag-and-drop currently always targets the current **channel** composer; thread attachments use the picker.

## Remaining
Local thumbnail preview before upload, progress/cancel API, paste from clipboard, persisted notification preferences, native Calls/screensharing, Boards/Playbooks/plugin parity, Windows toast click-through and real-server RAM and compatibility tests.
