# Mattermost Lite v0.59 — persistent message actions, thread quoting

Based on post menu UX in upstream `webapp/channels/src/components/post/post_options.tsx`. Implemented natively in egui.

- Floating message tools no longer disappear when the mouse leaves the message into an opened More/Reactions popup.
- Open menu belongs to a specific channel, root/timeline panel, and post. A different hovered post cannot steal an already open menu.
- Hover is maintained while moving over the floating toolbar; popup is dismissed by normal egui close behavior (click elsewhere or menu selection). Pins are cleared on thread/channel change and logout.
- New `Цитировать в обсуждении` uses the post thread root and inserts bounded blockquoted text in the thread composer, preserving previously typed reply and persisting protected drafts.
- Existing `Цитировать в ответе` also forces a draft save; empty content does not offer quote actions.

Manual QA: test More and reaction menus by moving outside the row, click-outside close, replies vs main timeline, and thread quotes on root and reply posts. Verify keyboard focus, light theme and narrow windows; no production-server or RAM measurement is claimed. CI unit tests and unsigned Windows x64 build are required.
