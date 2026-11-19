# Mattermost Lite v0.43 — expanded message search

## Added

- Native search facets in the toolbar (gear icon): **from user**, **in channel**, **has files**, **on date**, **after date**, **before date**.
- Existing **From me** and **Current channel** checkboxes take precedence over the freeform author/channel fields; the latter remain editable if the checkbox is off.
- Exact phrase queries in double quotes, wildcard suffixes, hashtags, exclusions, and manually entered Mattermost search operators continue passing unchanged to the server.
- A filter-only query (e.g. `on:2026-11-19` or `from:username`) is allowed when raw text is empty; no empty query reaches the API.
- Calendar dates must use ISO `YYYY-MM-DD` format, real dates are checked with chrono, reversed ranges and contradictory `on:` plus range filters are rejected in the UI with a human-readable message.
- Author and channel values are validated as a single safe username/channel token; spaces or extra operators cannot be injected through the UI facet fields.
- Validation stays client-side, and the same already connected Mattermost search endpoint enforces server access controls. No additional API calls or admin rights.
- Filter fields are session-local and never written to a preference file or log. Reset clears all. Unit tests cover valid queries and invalid dates/injection.

## Manual acceptance

1. Search for a phrase using quotes plus `from:` and `in:` filters; confirm server results match the same query typed in the official client.
2. Search `on:2026-11-19`, and a valid period `after:2026-01-01 before:2026-11-19` without a raw term.
3. Invalid dates such as 2026-02-29, reversed date ranges or `on:` together with `after:` should display a validation error, not send an API request.
4. Toggle «От меня» and «В текущем канале» and confirm they override freeform fields.
5. Reset all filters, search files, switch channels, jump to a post result or a threaded reply. Existing navigation must remain intact.
6. Verify large search result memory is still bounded by the existing backend and GUI.

## Limitations

- This version adds advanced post search via native REST but **not** file-content-specific result cards, file-type facets, cross-team UI picker or separate pop-out search windows. Those are separate parity gaps.
- Behavior depends on Mattermost server version, plan and search indexing. The client does not bypass inaccessible or archived channels.
