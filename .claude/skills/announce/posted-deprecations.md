# Posted deprecations

Entries move here from `pending-deprecations.md` once posted, with the release version.

## NetworkingService (posted 2026-12-07, ahead of the next release)

- **Deprecated in favour of:** ConnectionService.
- **Why:** NetworkingService was one of Shade's first services, and some of its early design choices don't scale.
- **Still works:** yes, for now. Existing games keep running, but new work should use ConnectionService.
- **Migration:** call `ConnectionService:Connect()` (pass the server address on the client), then open channels with `connection:OpenChannel({...})` and use `channel:Send(...)` / `channel.Received`. Servers can run extra lobbies on their own ports with `ConnectionService:Host(port)`. See the ConnectionService guide in the docs.
