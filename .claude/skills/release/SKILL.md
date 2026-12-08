---
name: release
description: Build and publish a Shade release on GitHub (Windows and Linux Studio, player, server and installer, plus the lsp-shade VS Code extension). Use when asked to cut, package or publish a release. Never push code or tags unless the user explicitly asks for that release to be published.
---

# Publishing a Shade release

A release has five downloads:

| File | Contents |
| --- | --- |
| `shade-<version>-linux-x64.tar.gz` | `shade_studio`, `shade_player`, `shade_server`, `shade_installer`, `luau-lsp` |
| `shade-<version>-windows-x64.zip` | the same programs as `.exe` |
| `luau-lsp-shade-<version>.vsix` | the VS Code extension, with the server for both platforms |
| `shade-installer-linux-x64` | the installer app on its own (no version in the name) |
| `shade-installer-linux-x64.tar.gz` | the same Linux installer in a tarball, which keeps its executable bit (browser downloads lose it, and file managers then refuse to run the bare file) |
| `shade-installer-windows-x64.exe` | the same for Windows |
| `shade-sar-linux-x64` / `shade-sar-windows-x64.exe` | the standalone SAR mod builder (not in the archives) |

Plus `SHA256SUMS`. No changelog is needed. The installer app, Studio's updater and the one-line installers in `install/` download these files by name from the latest release, so keep the names. The docs link to `https://github.com/thekingofspace/Shade/releases/latest/download/shade-installer-<platform>`, which only works while the installer names stay version-free.

## Release format contract

Shade 0.2.0 and later update themselves: Studio (Help > Check for Updates, and a background check) and the installer app both go through `crates/shade_update`. Installed copies only understand this format, so every release must keep it. 0.2.0 has to be able to find and install 0.2.1 and every later release.

- **Tag** `v<semver>` (for example `v0.2.1`), equal to `[workspace.package] version`. The updater compares the tag as semver with the running Studio's `CARGO_PKG_VERSION` and offers it only when it is newer.
- **Published as the latest release.** The updater reads `GET https://api.github.com/repos/thekingofspace/Shade/releases/latest`. Drafts, prereleases and tags with a prerelease part (`v0.3.0-rc.1`) are ignored, so publish a test build as a prerelease if it must not reach users.
- **Assets, by exact name**:
  - `shade-<version>-linux-x64.tar.gz`: the programs at the archive root (no top folder), with their executable bits.
  - `shade-<version>-windows-x64.zip`: the `.exe` programs at the zip root.
  - Both archives must contain `shade_studio` / `shade_studio.exe`; an archive without it is rejected.
  - `luau-lsp-shade-<version>.vsix`, `shade-installer-linux-x64`, `shade-installer-linux-x64.tar.gz`, `shade-installer-windows-x64.exe`, `shade-sar-linux-x64`, `shade-sar-windows-x64.exe`.
  - `SHA256SUMS`: `sha256sum` output (`<hex>  <file name>`, one line per asset) covering every other asset. The updater refuses an archive whose SHA-256 doesn't match its line (it also cross-checks GitHub's own asset digest).
- **shade-sar assets are part of the updater contract.** `shade-sar-linux-x64` and `shade-sar-windows-x64.exe` are plain executables at the release root (not inside the archives, no version in the name), each with a line in `SHA256SUMS`. The installer app, its CLI (`--install-sar`, `--update sar`), Studio's updater (every engine update also updates an installed shade-sar) and `install/install.sh` / `install/install.ps1` download them by exactly these names. They verify each one against `SHA256SUMS` and GitHub's digest like the archives; a mismatch, or a `SHA256SUMS` without a shade-sar line while the asset exists, makes the whole update fail and keep the old files. Never rename them. A release without them still installs and updates the engine (the installed shade-sar is kept, with a warning), so leaving them out is safe, but every release after 0.2.5 should ship them. Installing shade-sar on its own uses the release of the installed Studio (`releases/tags/v<version>`), so keep old releases' shade-sar assets in place.
- **Source at the tag.** Installs and updates put the engine source next to the programs (`source/`, used to compile games): a shallow git fetch of `refs/tags/v<version>` from `https://github.com/thekingofspace/Shade.git`, or the tag archive `https://github.com/thekingofspace/Shade/archive/refs/tags/v<version>.tar.gz` without git. Never delete or move a released tag.
- **Changing the format** (asset names, archive layout, checksum file, repository): change `crates/shade_update` to accept both the old and the new format, ship that in a release, and only switch the format in a later release. Installed copies can't follow a change they don't know about.

This guide assumes you have push rights to the repository and `gh` is logged in
(`gh auth status`). Do not push code, tags or releases unless the user asked for
this release to go out.

## 1. Check the tools

```bash
rustup target list --installed | grep x86_64-pc-windows-gnu
which x86_64-w64-mingw32-g++ cmake ninja npm zip gh
```

Missing pieces:

- Rust Windows target: `rustup target add x86_64-pc-windows-gnu`
- MinGW (Arch): `sudo pacman -S mingw-w64-gcc`
- The `luau` submodule: `git -C lsp-shade submodule update --init --recursive`

## 2. Pick the version

The version lives in two places. Keep them equal.

- `Cargo.toml`, `[workspace.package] version`
- `lsp-shade/editors/code/package.json`, `"version"`

Commit the bump on its own (`Release <version>`) before building, so the tag
points at the code that was built. The version must be a plain semver
(`0.2.1`), and the tag is `v` plus that version (see the contract above).

## 3. Check the code

Run the usual targeted tests (see CLAUDE.md, never `--workspace`):

```bash
cargo test -p shade_core -p shade_class -p shade_tween -p shade_extensions -j 4
```

The tree must be clean: `git status --short` prints nothing.

## 4. Build everything

```bash
.claude/skills/release/build.sh
```

It builds the Linux and Windows Rust binaries, cross-compiles `luau-lsp` for
both platforms, packs the extension with both server binaries
(`bin/server` and `bin/server.exe`), and writes the archives and checksums to
`release/<version>/` (git-ignored). Set `JOBS=8` to build faster. The Windows
build is slow, so expect a long wait.

## 5. Smoke test the builds

- Linux: `release/<version>/linux/shade_studio` opens the home screen, a sample
  project opens, Play works.
- Windows: run `shade_studio.exe` on Windows (or under `wine`) and do the same.
- Installer: `release/<version>/shade-installer-linux-x64` opens its window and
  shows the latest published release. `shade-installer-linux-x64 --check` prints it.
  To try an install without touching your real one, pass `--dir` with a scratch
  folder and set `SHADE_DESKTOP_DIR`, `SHADE_MENU_DIR`, `SHADE_ICONS_DIR`,
  `SHADE_COMMAND_DIR` and `SHADE_INSTALLER_CONFIG` to scratch folders and
  `SHADE_PATH_FILE` to a scratch file too (the last keeps Windows' user PATH
  untouched).
- shade-sar: `release/<version>/shade-sar-linux-x64 --help` runs, and
  `shade-installer-linux-x64 --install --components sar --dir <scratch>` (with the
  scratch variables above) installs it once the release is published.
- Extension: `code --install-extension release/<version>/luau-lsp-shade-<version>.vsix`,
  open a Shade project, check hover and autocomplete on `game:GetService`.

Studio compiles games from the engine source. The installer app, the scripts and
Studio's updater put the source at the same tag in `source/` next to the
programs, where Studio finds it. Only people who unpack an archive by hand need
Settings > Studio > Engine source.

## 6. Tag and publish

```bash
VERSION=<version>
git tag -a "v$VERSION" -m "Shade $VERSION"
git push origin "v$VERSION"
gh release create "v$VERSION" \
  --title "Shade $VERSION" \
  --notes "Windows and Linux builds of Shade Studio, player and server, the Shade installer, and the luau-lsp-shade VS Code extension. Installed copies of Shade 0.2.0 or later offer this update in Studio (Help > Check for Updates)." \
  "release/$VERSION/shade-$VERSION-linux-x64.tar.gz" \
  "release/$VERSION/shade-$VERSION-windows-x64.zip" \
  "release/$VERSION/luau-lsp-shade-$VERSION.vsix" \
  "release/$VERSION/shade-installer-linux-x64" \
  "release/$VERSION/shade-installer-linux-x64.tar.gz" \
  "release/$VERSION/shade-installer-windows-x64.exe" \
  "release/$VERSION/shade-sar-linux-x64" \
  "release/$VERSION/shade-sar-windows-x64.exe" \
  "release/$VERSION/SHA256SUMS"
```

Add `--draft` to look it over on GitHub before it goes public, then
`gh release edit "v$VERSION" --draft=false`.

## 7. Check the release

```bash
gh release view "v$VERSION"
```

All nine files are attached and the sizes look right (the Windows zip and the
Linux archive are each tens of megabytes, the installers a few megabytes). Then
check that the updater sees it: `shade-installer-linux-x64 --check` prints the
new version as the latest release, "with shade-sar".

## 8. Announce it

Once the release is public (not a draft), post its changelog and any deprecations to Discord with the `announce` skill (`.claude/skills/announce/SKILL.md`): the changelog goes to the changelog webhook, and every entry in `.claude/skills/announce/pending-deprecations.md` (plus anything else this release deprecates) goes to the deprecations webhook. Dry-run first, then post, then move the posted deprecations to `posted-deprecations.md` with the version.
