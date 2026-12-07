# Shade

Shade is a game engine with a Roblox-like instance model, Luau scripting and a Bevy renderer, plus its own editor, Shade Studio.

**Documentation: [thekingofspace.github.io/Shade](https://thekingofspace.github.io/Shade/)**

The docs cover installing and using Studio, scripting with Luau, the full API reference and how to build and ship a game.

## Install

Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.ps1 | iex
```

This installs the latest release with the engine source and adds Shade Studio to your desktop and app menu. Run the same command again to update. When Rust isn't installed, the script asks whether to install it with rustup (`SHADE_INSTALL_RUST=1` or `0` decides without asking). The [installer app](https://thekingofspace.github.io/Shade/#/getting-started) has the same option.

## Requirements

Studio compiles games with Rust's cargo, so a machine that builds games needs:

- **Rust** (stable, with cargo), installed with [rustup](https://rustup.rs). On Windows, Shade builds for `x86_64-pc-windows-gnu`: use rustup's `--default-host x86_64-pc-windows-gnu`, or `rustup target add x86_64-pc-windows-gnu` next to an MSVC toolchain.
- **A C/C++ compiler**: `cc` and `c++` on Linux; MinGW-w64 `gcc` and `g++` on Windows (for example from [MSYS2](https://www.msys2.org): `pacman -S mingw-w64-x86_64-gcc`, then add `C:\msys64\mingw64\bin` to `PATH`).
- **On Linux, Bevy's system libraries**: `pkg-config` and the ALSA, udev, X11, Wayland and xkbcommon development packages (for example `sudo apt install build-essential pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev`).
- **Optional, for Windows builds on Linux**: `rustup target add x86_64-pc-windows-gnu` and the MinGW-w64 cross compiler (`mingw-w64` on Debian/Ubuntu, `mingw-w64-gcc` on Arch).

Players need none of this. [Requirements](https://thekingofspace.github.io/Shade/#/getting-started) in the docs has the commands for each distribution.

## Credits

The Luau language server in `lsp-shade/` (autocomplete, type checking and hover info for Shade scripts) is a fork of [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp) by JohnnyMorganz, used under the MIT License. Thanks to its authors for the foundation it provides.

## License

Shade is released under the [MIT License](LICENSE). The luau-lsp code in `lsp-shade/` keeps its own MIT license in `lsp-shade/LICENSE.md`.
