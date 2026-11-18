# Mattermost Lite 0.18 — server-side scheduled messages

## What was implemented
- Official `POST /api/v4/posts/schedule`: create a scheduled channel message or thread reply, one-time delivery.
- Official `GET /api/v4/posts/scheduled/team/{team_id}?includeDirectChannels=true`: inspect server-owned scheduled posts, up to 80 results.
- Official `DELETE /api/v4/posts/schedule/{scheduled_post_id}`: cancel after explicit user confirmation.
- Local Windows date/time input (`YYYY-MM-DD HH:MM`) validated using chrono; ambiguous or nonexistent DST times are rejected. Must be 1 minute to 365 days in the future.
- HTTPS API uses the existing authenticated session; the client does not store a timer, extra credential, or delayed message content on disk.
- The source draft remains intact until the server confirms success. Only an unchanged matching draft is removed; a newly edited draft is preserved.
- Request error leaves the scheduling dialog open and shows a short server error without logging the message body.

## Compatibility
Server release 10.3 or newer is required; some editions, licenses or administrators may disable scheduling. If unavailable, the UI reports an error and ordinary send remains functional.

## Resource limits
- Scheduled posts GET response is capped at 2 MiB before JSON deserialization.
- The UI keeps no more than 80 scheduled posts, with message previews capped at 200 Unicode characters.
- No polling of scheduled items in the background. The user refreshes the list explicitly.
- No filesystem persistence for the server's schedule.

## Not yet implemented
- Editing/rescheduling an existing scheduled message.
- Weekly recurring messages, attachments on scheduled messages and scheduled-send notifications.
- Full Windows toast click-through, Calls/screen sharing and plugin/Boards/Playbooks native support.
- Live integration tests against a licensed test Mattermost server and real workstation RAM/UX measurements.

No SSO, no hardcoded corporate endpoints or private details.
