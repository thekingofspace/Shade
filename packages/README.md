# Shade packages

Each folder here is a Shade extension crate that Studio can install into a project from **Project > Packages…**. `index.json` lists them with their versions and the SHA-256 of every file; Studio reads it from this folder on the default branch (`https://raw.githubusercontent.com/thekingofspace/Shade/HEAD/packages/index.json`), so merging a package publishes it.

| Package | What it does |
| --- | --- |
| [`discord-presence`](discord-presence/) | `DiscordService:SetActivity` shows what the player is doing on their Discord profile. |
| [`voice-chat`](voice-chat/) | `VoiceChatService` adds voice channels to ConnectionService connections: server-side routing and mutes, speakers played through `Sound`/`SoundEmitter` instances, sound graph parameters driven by voice, and recordings saved, loaded and sent by Id. |

## Adding a package

1. Put the extension crate in `packages/<name>/`. `<name>` is lowercase letters, digits, `-` and `_`, and becomes `extensions/<name>/` in projects.
2. Its `Cargo.toml` depends on the engine by path: `shade_core = { path = "../../crates/shade_core" }` (Studio repoints it at the user's engine on install). The `[package] version` is the package version.
3. Add `shade-package.json`:

   ```json
   {
     "name": "<name>",
     "display_name": "Readable Name",
     "description": "One or two sentences for the package list.",
     "author": "You",
     "license": "MIT",
     "tags": ["tag"],
     "homepage": "",
     "min_shade": "0.2.2",
     "platforms": ["linux", "windows"]
   }
   ```

4. Add a `README.md` with setup steps and a Luau example.
5. From the repository root, regenerate the index:

   ```bash
   cargo run -p shade_update --example package_index
   ```

   `--check` only verifies it; `cargo test -p shade_update` fails when it is out of date.
6. Commit the folder and `index.json` together.

For a new version, bump `version` before committing the changed files, then run the generator: the previous version stays installable through the commit that holds it.

Hidden files, `target/` and `Cargo.lock` are never part of a package. To try a package in Studio before it is merged, start Studio with `SHADE_PACKAGES_INDEX=<path to this folder>`.

The full guide, index format and lockfile are in [docs/pages/packages.md](../docs/pages/packages.md).
