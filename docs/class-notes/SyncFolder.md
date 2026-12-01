A [Folder](Folder.md) whose scripts are stored in a project folder you choose, and kept in sync with that folder by Studio.

With `DefaultPath` set, every script inside the SyncFolder is saved under that folder, following the tree below the SyncFolder:

- A `Script` is saved as `Name.script.luau`.
- A `ModuleScript` is saved as `Name.luau`.
- A script that has scripts inside it is saved as `Name/init.script.luau` or `Name/init.luau`.
- Folders and other instances between the SyncFolder and the script become subfolders.

In edit mode Studio rescans the folder every 1.5 seconds. A new `.luau` file adds a `Script` or `ModuleScript` (and `Folder`s for its subfolders). When a file Studio saw before is deleted, its script instance is removed. A SyncFolder inside another SyncFolder handles its own path. With `DefaultPath` empty, scripts use the normal `scripts/` layout described in [Scripts](BaseScript.md).

The script services ([GameScriptService](GameScriptService.md), [ServerScriptService](ServerScriptService.md), [GameModuleService](GameModuleService.md)) have the same `DefaultPath` property.

## Properties

### DefaultPath

Folder for the scripts, relative to the project root, such as `src/combat`. Backslashes become `/`, and leading or trailing slashes are removed. Absolute paths and paths with `..`, `.` or `:` segments raise an error.
