# Native Markdown renderer

The message display uses `egui_commonmark 0.20.0` matched to `eframe/egui 0.31`. It renders formatted text, block quotes, lists, tables, links, code blocks, strikethrough, and common Markdown syntax. External image fetching and SVG are disabled; images should only come through authenticated Mattermost file preview APIs.

The UI still differs from the official web app for @mention highlighting, custom emoji, spoilers, syntax features and plugin-specific post types.

Due to memory constraints, the app uses bounded post history and file previews. Measure runtime memory on actual devices before promising a specific RAM footprint.
