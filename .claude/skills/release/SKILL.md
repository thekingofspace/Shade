---
name: release
description: Build and publish a Shade release on GitHub (Windows and Linux Studio, player and server, plus the lsp-shade VS Code extension). Use when asked to cut, package or publish a release. Never push code or tags unless the user explicitly asks for that release to be published.
---

# Publishing a Shade release

A release has three downloads:

| File | Contents |
| --- | --- |
| `shade-<version>-linux-x64.tar.gz` | `shade_studio`, `shade_player`, `shade_server`, `luau-lsp` |
| `shade-<version>-windows-x64.zip` | the same programs as `.exe` |
| `luau-lsp-shade-<version>.vsix` | the VS Code extension, with the server for both platforms |

Plus `SHA256SUMS`. No changelog is needed. The one-line installers in `install/` download these files by name from the latest release, so keep the names.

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
points at the code that was built.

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
- Extension: `code --install-extension release/<version>/luau-lsp-shade-<version>.vsix`,
  open a Shade project, check hover and autocomplete on `game:GetService`.

Studio compiles games from the engine source. Users of a binary release set
Settings > Studio > Engine source to a checkout of this repository at the same
tag. Say so in the release notes.

## 6. Tag and publish

```bash
VERSION=<version>
git tag -a "v$VERSION" -m "Shade $VERSION"
git push origin "v$VERSION"
gh release create "v$VERSION" \
  --title "Shade $VERSION" \
  --notes "Windows and Linux builds of Shade Studio, player and server, plus the luau-lsp-shade VS Code extension. Set Settings > Studio > Engine source to this tag's source to compile games." \
  "release/$VERSION/shade-$VERSION-linux-x64.tar.gz" \
  "release/$VERSION/shade-$VERSION-windows-x64.zip" \
  "release/$VERSION/luau-lsp-shade-$VERSION.vsix" \
  "release/$VERSION/SHA256SUMS"
```

Add `--draft` to look it over on GitHub before it goes public, then
`gh release edit "v$VERSION" --draft=false`.

## 7. Check the release

```bash
gh release view "v$VERSION"
```

All four files are attached and the sizes look right (the Windows zip and the
Linux archive are each tens of megabytes).
