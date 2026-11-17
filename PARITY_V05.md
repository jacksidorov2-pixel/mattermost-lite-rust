# Native channel and people integration (v0.5)

## Features implemented in code
- Browse or search public channels in the selected team (max 80 results)
- Join a channel; leave a channel with explicit confirmation
- Create public and private channels, invite additional members when allowed
- Inspect up to 100 channel members and open a user profile; initiate a direct message from profile
- Set own availability to online / away / DND / offline via official Mattermost API
- View pinned posts for the selected channel
- Navigate from search and saved posts to the specific message with 30 messages of surrounding context
- Native username suggestions while composing `@mention` text
- All operations respect server permissions and use the current authenticated REST session
- No SSO included

## Remaining feature gap
- Advanced channel administration, removing other members, team membership tools
- Rich username mentions with server-linked identifiers and group/channel autocomplete
- Full presence streaming, typing indicators, read receipts beyond current counters
- Custom status emoji, full user settings, per-channel notification preferences
- Calls, screen sharing and native plugin support (Boards/Playbooks)
- Real-server integration and RAM benchmarks; compile success alone is insufficient

Do not include internal hostnames, credentials or personal data in CI logs or GitHub issues.
