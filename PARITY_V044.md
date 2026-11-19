# Mattermost Lite v0.44 — native server-backed message reminders

## Added

- **Remind later** appears in the message's `...` action menu, in channels, DMs, group DMs and discussions.
- Supports 30 minutes, 1 hour, 2 hours, tomorrow (24 hours), or a custom date and local time, with the same DST-safe parser already used for scheduled posts.
- Executes `POST /api/v4/users/{current_user_id}/posts/{post_id}/reminder` with Unix timestamp milliseconds `target_time`. No local timer, background polling, or need to keep the Lite app running.
- The server sends the user a DM notification for the original message when scheduled; server enforces existing `read_channel` permission, supported version (message reminders from 7.10), one reminder per post and any plan restrictions.
- Pure millisecond time validation: at least one minute in future, at most a year. Quick presets account for clock changes using UTC instants rather than guessing local DST shifts.
- Confirmation only follows a successful server response. On failure, the dialog remains open with the exact error and user can choose another time or cancel. No hidden or optimistic success.
- No message text, credentials or reminder details are stored in local settings, caches or logs. Switching context, logout and closing dialog clear local reminder UI state; server reminders continue independently after successful scheduling.
- New unit tests for timezone-independent quick presets and invalid/overflowed schedules; Windows executable v0.44.0.

## Manual Windows checks

1. Open an arbitrary post in channel/DM/thread, choose `...` → `Напомнить позже…`.
2. Select 30 minutes / 1 hour / 2 hours / tomorrow; confirm success and server delivery through the Mattermost bot DM when due.
3. Use a custom date/time near a DST transition. Ambiguous or nonexistent local clock times must be rejected, as with scheduled messages.
4. Verify error state for unsupported server version, restricted permissions or existing reminder; do not lose dialog state.
5. Open a reminder dialog, switch to another channel: UI does not apply the earlier post's result to the new conversation.
6. Restart Lite after setting a reminder: server remains responsible for delivery, no client background jobs needed.

## Remaining parity gaps

Recurring reminders and arbitrary calendar sync are not part of Mattermost's native one-time reminder feature. Calls, screen sharing, Boards/Playbooks, rich interactive plugin posts, full edit history and forwarding still require separate implementations and sometimes server-side integrations.
