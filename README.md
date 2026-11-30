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

This installs the latest release with the engine source and adds Shade Studio to your desktop and app menu. Run the same command again to update.

## Credits

The Luau language server in `lsp-shade/` (autocomplete, type checking and hover info for Shade scripts) is a fork of [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp) by JohnnyMorganz, used under the MIT License. Thanks to its authors for the foundation it provides.

## License

Shade is released under the [MIT License](LICENSE). The luau-lsp code in `lsp-shade/` keeps its own MIT license in `lsp-shade/LICENSE.md`.
