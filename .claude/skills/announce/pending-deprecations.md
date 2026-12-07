# Pending deprecations

Post these with the next published release, then move them to `posted-deprecations.md` with the version.

## RaycastParams/OverlapParams string FilterType

- **Deprecated in favour of:** `Enum.RaycastFilterType.Exclude` / `Enum.RaycastFilterType.Include`.
- **Why:** an enum autocompletes and is checked as soon as you assign it.
- **Still works:** yes. `"Exclude"`, `"Include"` and Roblox's `Blacklist`/`Whitelist` are still accepted (also as `Enum.RaycastFilterType.Blacklist`/`Whitelist` aliases).
- **Migration:** `params.FilterType = Enum.RaycastFilterType.Include` instead of `params.FilterType = "Include"`.
