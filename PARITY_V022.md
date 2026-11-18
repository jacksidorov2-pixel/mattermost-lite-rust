# Mattermost Lite 0.22 — desktop reliability and session restoration

## Behavior changes
1. **Windows toast sender** — Own AppUserModelID and per-user Windows Start Menu shortcut created with COM, avoiding the Windows PowerShell identity. The Windows notification settings and enterprise policy can still hide banners.
2. **Recent DMs** — Default 20 recently active direct/group conversations, adjustable to 10/40/100. Favorite/unread/current conversations are always shown. Server data is never deleted.
3. **Channel smoothness** — Five-entry, at most 120 posts per channel in-memory cache repaints existing posts immediately, then reconciles new data from the server. No message-cache data is written to disk.
4. **Icons** — Actual drawn lock and group-participant indicators instead of raw "L" and "G" placeholders.
5. **Tray restore** — Native callbacks directly request visible, unminimized, focused Windows viewport; periodic hidden-window wakeups remain bounded.
6. **Secure session** — Bearer token written to a current-user DPAPI-encrypted session file under the Windows profile, never plaintext. On startup the token is checked against the server; expired tokens are discarded. Explicit logout clears local token and makes the server logout request when applicable. No password or OTP saved.
7. **MFA** — Login and password first. Only a distinct Mattermost MFA-required response opens the second code step; wrong password remains an error. Server URL and token-mode controls are under collapsed advanced settings.

## Limitations and testing
- The native shell AUMID shortcut must be allowed by the system administrator. Windows notifications can be suppressed by Do Not Disturb, blocked app preferences or organization policy.
- A restored server session must still be valid; new credentials are required after token expiry or explicit logout.
- Do not copy the encrypted session file to another Windows account: DPAPI binds it to the original Windows user context.
- Recent DMs are hidden from the sidebar, not closed or removed from Mattermost.
- The 5-channel history is volatile and capped; a first visit still awaits the server response.
- Integration test the Win32 tray, MFA flow, visible toast banners and session restore using an authorized Windows desktop and server. CI confirms only tests and binary build.
- SSO is intentionally out of scope; application remains native Rust/egui.
