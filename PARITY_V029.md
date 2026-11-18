# Mattermost Lite v0.29 — sidebar order, message emoji picker, image zoom

## New functionality
- Custom sidebar categories support **Move up** / **Move down** from their context menus.
- The backend retrieves the server-current category order and persists all IDs through the official Mattermost order endpoint. Built-in categories cannot be targeted; channel assignments are untouched.
- The composer in both channels and threads now opens the existing emoji selector. Standard emoji insert as Unicode and corporate emoji as Mattermost `:shortcode:` text.
- The target channel and thread are captured when the picker opens. If the conversation changes before selection, the emoji is not inserted into the wrong draft.
- The enlarged image viewer now has zoom controls (50–400%) and authenticated download access. Original decode remains bounded to protect RAM.

## Tests and caveats
- Tests cover category ordering, incomplete server order, rejecting built-in category moves and out-of-range moves.
- Tests cover picker context association for channel and thread, plus Unicode and corporate shortcode insertion.
- Requires permission to persist sidebar changes on the Mattermost server. A successful Windows build is not a real-server integration test.
- Still pending: clipboard image paste, direct drag-and-drop category reordering, full color Unicode emoji coverage and cold-start Windows toast activation.
