# Packages

Packages are ready-made [project extensions](building.md#project-extensions) that you install from Studio instead of writing them yourself. The official list lives in the [`packages/` folder of the Shade repository](https://github.com/thekingofspace/Shade/tree/master/packages): every package is a Rust crate in its own folder, and `packages/index.json` lists them with their versions and the SHA-256 of every file.

The first package is **Discord Rich Presence** (`discord-presence`), which adds a `DiscordService` that shows what the player is doing on their Discord profile. See [its README](https://github.com/thekingofspace/Shade/tree/master/packages/discord-presence).

## Installing a package

Open **Project > Packages…** (or **Packages** in the Extensions group of the Plugins tab).

1. The window downloads the index (again when its copy is more than 10 minutes old, or when you press **Refresh**) and lists every package with its description, latest version, author, tags and whether this project has it installed. Search by name, description, author or tag, or pick a tag.
2. Press **Install**. The first time you install a package, Studio asks you to confirm: *Packages are Rust code that is compiled into your game and Studio. Only install packages you trust.* It doesn't ask again for that package (**Settings > Studio > Package index > Ask again** resets this).
3. Studio downloads every file, checks its size and SHA-256 against the index, and only then writes anything. The package goes into `extensions/<name>/`, and `extensions/packages.lock.json` records the version and checksums.
4. The window offers **Rebuild and Reload Extensions**, which [builds the package into Studio](extensions.md#reloading-extensions-in-studio) and restarts without losing unsaved work. Compile links it into the game and server like any other extension.

Packages that need a newer Shade, or don't support your platform, show why and can't be installed.

### Updating

When the index has a newer version, the package shows **Update available: 0.1.0 → 0.2.0** and an **Update** button. Updating shows a summary first: how many files changed, were added or were removed. If you edited any of the package's files, Studio lists them and installs only after you tick **Replace my changes**. Either way, the previous folder moves to `.shade/trash/packages/<time>/` first, so nothing is lost. Files you added to the package folder yourself (not part of any version) are copied into the new version.

**Reinstall** appears when the installed files no longer match the lockfile (you edited or deleted some). It restores them the same way.

### Removing

**Remove** moves `extensions/<name>/` to `.shade/trash/packages/<time>/` and drops the package from the lockfile. Rebuild and reload afterwards so Studio unloads it.

### The lockfile

`extensions/packages.lock.json` belongs in your project's git. For each package it records the version, the crate name, where it came from, and each file's SHA-256 as published (plus the SHA-256 as installed when Studio rewrote the file). Studio compares the folder with it to find local changes.

```json
{
  "schema": 1,
  "packages": {
    "discord-presence": {
      "version": "0.1.0",
      "crate": "shade_discord_presence",
      "source": "https://raw.githubusercontent.com/thekingofspace/Shade/HEAD/packages",
      "files": [
        { "path": "Cargo.toml", "sha256": "…", "installed": "…" },
        { "path": "src/lib.rs", "sha256": "…" }
      ]
    }
  }
}
```

A package's `Cargo.toml` depends on the engine with `shade_core = { path = "../../crates/shade_core" }`. On install Studio points every `shade_*` path dependency at the engine source it compiles with (**Settings > Studio > Engine source**), which is why `Cargo.toml` usually has an `installed` checksum.

### Errors

Every failure shows in the window and in the Output (source `Packages`), and changes nothing:

- **Network:** "Could not reach raw.githubusercontent.com…". If Studio loaded the index before, it shows the cached copy with an "Offline" note.
- **Checksum:** "src/lib.rs failed its checksum (SHA-256 …, the index lists …). It was changed or tampered with; nothing was installed."
- **Shade version or platform:** "needs Shade 0.3.0 or newer (this is 0.2.2)".
- **Local changes:** an update over edited files needs your confirmation (IPC: `"overwrite": true`).

## Where the index comes from

By default Studio reads `https://raw.githubusercontent.com/thekingofspace/Shade/HEAD/packages/index.json`, the repository's default branch, so a package is available as soon as it is merged; no release is needed. Downloads are cached in Studio's config folder (`packages/` next to `settings.json`): the index with its ETag, so an unchanged index costs one small request, and files by SHA-256, so reinstalling needs no download.

To use another index, set **Settings > Studio > Package index**, or the `SHADE_PACKAGES_INDEX` environment variable (it wins over the setting). Either takes:

- a URL of the folder that holds `index.json`, or of `index.json` itself;
- a local folder or `file://` URL, for example a checkout of the repository's `packages/` folder while you work on a package.

```bash
SHADE_PACKAGES_INDEX=~/src/Shade/packages shade_studio ~/Games/MyGame
```

Older versions in the index point at the git commit that holds them; Studio downloads those from `raw.githubusercontent.com` at that commit, so they can only be installed from a GitHub index.

Studio IPC has [`packages_list`, `packages_install` and `packages_remove`](ipc.md#packages-list) for tools and assistants.

## Publishing a package

1. Make the extension in a project first (**Project > New Extension…**, see [Project extensions](building.md#project-extensions) and [Extension hooks](extensions.md)) and test it with Reload Extensions and Compile.
2. Copy the crate to `packages/<name>/` in the Shade repository. `<name>` is the package name: lowercase letters, digits, `-` and `_`. It is also the folder name under the project's `extensions/`.
3. In its `Cargo.toml`, depend on the engine by path: `shade_core = { path = "../../crates/shade_core" }`. Set `version`; that is the package version. Prefix the crate name (`shade_<name>`) so it doesn't clash with crates.io crates.
4. Add `packages/<name>/shade-package.json`:

   ```json
   {
     "name": "discord-presence",
     "display_name": "Discord Rich Presence",
     "description": "One or two sentences for the package list.",
     "author": "Your name",
     "license": "MIT",
     "tags": ["discord", "social"],
     "homepage": "https://github.com/…",
     "min_shade": "0.2.2",
     "platforms": ["linux", "windows"]
   }
   ```

5. Add a `README.md` with setup steps and a Luau example.
6. Run the generator from the repository root:

   ```bash
   cargo run -p shade_update --example package_index
   ```

   It hashes every file (hidden files, `target/` and `Cargo.lock` are skipped), checks paths, names and versions, and rewrites `packages/index.json`. `--check` only verifies the index is current; `cargo test -p shade_update` does the same check.
7. Commit the folder and `index.json` together and open a pull request.

To publish a new version, bump `version` in `Cargo.toml` **before committing the new files** and run the generator: it keeps the previous version in the list and records the newest commit whose files match that version's checksums, so it stays installable. A version whose files no longer exist in any commit is dropped with a warning.

### Rules for packages

- Only text and asset files; at most 2000 files, 16 MB per file and 64 MB per version.
- No paths with `..`, absolute paths, backslashes, hidden files or Windows device names (`CON`, `NUL`…).
- Follow the [engine rules](engine.md#the-scheduler): never block the main thread, do I/O on threads or `shade_core::tasks`, and fail quietly with an Output warning when an outside service is missing.
- Build on Linux and Windows, or list only the platforms you support in `platforms`.

## Index format

`packages/index.json` (schema 1):

| Field | Meaning |
| --- | --- |
| `schema` | Format version. Studio refuses an index with a newer schema and asks you to update Shade. |
| `packages[].name` | Package name and install folder. |
| `packages[].display_name`, `description`, `author`, `license`, `tags`, `homepage` | Shown in the Packages window. |
| `packages[].path` | The package's folder, relative to `index.json`. |
| `packages[].crate` | The Cargo package name. |
| `packages[].latest` | The version Install picks. It must be in `versions` and have no `ref`. |
| `packages[].versions[].version` | Semver version. |
| `packages[].versions[].min_shade` | Oldest Shade version that can build it. |
| `packages[].versions[].platforms` | `linux`, `windows`. |
| `packages[].versions[].ref` | For older versions: the git commit whose copy of `path` holds these files. |
| `packages[].versions[].files[]` | `path` (relative to the package folder, `/`-separated), `size` in bytes and lowercase hex `sha256`. |
