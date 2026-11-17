# Native channel configuration v0.7

Implemented via official Mattermost API:
- PUT /api/v4/channels/{channel_id}/patch — changes only allowed fields, with header-only updates for direct or group conversations.
- PUT /api/v4/channels/{channel_id}/members/{current_user_id}/notify_props — change the current user's desktop notification preference (default / all / mentions / none).
- The server applies permissions; the client reports errors rather than silently skipping a denied change.
- Lite's optional generic native toast is silenced for channels configured as none or mention; mention-specific notifications still require additional work.
- Preferences are retrieved through the existing per-channel membership metadata; no separate copy of the user's settings is written to disk.

Still missing: complete channel administration, channel role management, category drag-and-drop, native calls and screen sharing, Boards, Playbooks, and plugin parity. No SSO.
