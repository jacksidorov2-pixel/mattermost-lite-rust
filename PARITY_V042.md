# Mattermost Lite v0.42 — built-in and integration slash commands

## New functional parity

- Messages beginning with a valid **/slash** trigger route to the official Mattermost `POST /api/v4/commands/execute` endpoint, not to ordinary `/posts`. User identity and permissions are enforced by Mattermost. No admin access required.
- Commands work from the main channel composer, and pass `root_id` to the server from thread composers (the exact treatment of thread context depends on the command/integration).
- A lightweight autocomplete catalog is requested on demand once per team via `GET /api/v4/teams/{team_id}/commands/autocomplete`. A user may also type a command manually if the catalog endpoint is unavailable. The top eight matching triggers are shown; selection inserts the trigger.
- A toolbar button **«Команды /»** provides discovery without memorizing the slash syntax.
- Executions are serialized through the existing Rust worker, preserving HTTP behavior and existing low-RAM design.
- On success, the original draft is removed **only if it still matches** the executed command and the relevant channel/thread. On failures (forbidden/disabled/invalid command/network failure), the draft remains intact with an error message so the user can edit or retry it.
- Ephemeral text responses are displayed in a separate local Markdown area labeled **«Ответ команды · только для вас»**. This text is deliberately not persisted to disk and is capped to 8 KiB.
- Regular in-channel responses are refreshed from the existing post API and are not duplicated by adding a synthetic local post.
- Command catalog is limited to 100 records and description field lengths; it is cleared on logout. Command arguments are neither logged nor sent elsewhere by Lite.

## What remains unsupported

- Mattermost interactive plugin dialogs, dynamic argument suggestions, post-actions/Blocks, and all third-party plugin custom UI are not reproduced by this version.
- Ephemeral responses containing rich attachments or interactive actions show a fallback explanation rather than pretending to render those controls. Server-side integrations/plugins must already be configured by administrators.
- A plugin that disregards `root_id` may send its response to the channel instead of the source thread. Test this behavior against your server.
- The command executor uses the current user’s permissions. It does not grant new access or bypass any restrictions.

## Manual Windows tests

1. In a channel type `/`; verify catalog suggestions or that manual command entry remains possible.
2. Try an available harmless built-in command, e.g. `/help`; verify the command text is **not** published literally in chat.
3. Run a server-supported custom command and check that response is shown (ephemeral) or loaded as a real channel post (in_channel) without duplication.
4. Test unknown/forbidden command: show an error, keep draft untouched.
5. Switch channels or threads while command is executing. The response must not clear the draft of the new context.
6. Test `/command` in a thread and inspect where the command posts its response on your server.
7. Test using a DM/GM; command execution must include team context even though the channel itself has no team ID.
8. Check latency and RAM. Full integration verification requires a live user account and the server’s actual command integrations.

## References

- Mattermost documented standard command executor `/api/v4/commands/execute`.
- Mattermost team-level autocomplete endpoint `/teams/:team_id/commands/autocomplete`.
