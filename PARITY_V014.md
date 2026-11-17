# Mattermost Lite v0.14 — Windows icon & emoji readability

## Problem addressed
Some Windows installations show empty rectangles for exotic Unicode pictograms in a native egui application. This can occur even with UTF-8 input because glyph fallback differs from Electron/Chromium.

## Changes
- On Windows, load already installed Segoe UI, Segoe UI Symbol and Segoe UI Emoji fonts from the OS fonts folder at startup; use them before egui's included fonts. Monospace/code font remains first in its family.
- Do not distribute any font bytes; each installed font is loaded once, its size checked (4 KiB to 16 MiB), and glyphs rasterized lazily.
- Native vector drawing replaces fragile Unicode symbols for important small buttons: search, refresh, add, settings, emoji, pin, bookmarks, users, attachments and notifications.
- Replace remaining problematic decorative symbols in key navigation buttons with readable labels.
- Standard emoji shortcodes are rendered as Unicode only if the font stack can display them; otherwise display the shortcode. Reaction labels and picker cells also have fallbacks.
- Add client-wide UI zoom adjustment from the profile menu and shortcuts (Ctrl+plus, Ctrl+minus, Ctrl+0), bounded to 80–160%.
- User status uses a colored presence indicator instead of colored dot emoji.

## Limitations
- Font coverage detection does not guarantee color emoji or correct joining of complex Unicode sequences. egui's glyph renderer may still render some complex ZWJ/skin-tone emoji in monochrome.
- Exact official Mattermost styling and color-emoji rendering remain incomplete.
- This is a Windows runtime-font fix; no third-party font downloads.
- Native vector controls add no image downloads or new retained large textures.

## Validation
Windows Rust tests and release CI, with integrity check of the EXE. Visual font behavior must also be inspected on the user's Windows desktop. RAM metrics remain to be measured after upgrade.
