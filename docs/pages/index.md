# Shade

Shade is a game engine with Luau scripting, an instance-based scene tree and its own editor, Shade Studio.
You build games in Shade Studio and ship them as standalone Windows and Linux programs, ready to sell on Steam or other storefronts.

![A rocky island with palm trees in an open ocean, surrounded by breaking waves and shoreline foam](images/island.jpg)

## Start here

- [Getting started](getting-started.md): build Studio, make a project, write your first script.
- [Project files](project-files.md): what each file in a project is for.
- [Studio](studio.md): a tour of the editor.

## Scripting

- [Globals](api/globals.md): `game`, `workspace`, `script`, `task`, `require` and the rest.
- [Instances](api/instance.md): the base class every object shares.
- [Services](api/services.md): `game:GetService(...)` and what each service does.
- [GUI](api/gui.md): screen, billboard and surface GUI, and input with `UISink`.
- [Server-side code](server.md): server scripts, networking and data stores.

## Tools

- [Luau LSP](lsp.md): autocomplete and type checking in VS Code.
- [Shaders](shaders.md): surface shaders, textures and effect mediums. Start with [first steps](shader-basics.md), then copy from the [recipes](shader-recipes.md).
- [Studio plugins](plugins.md): extend Studio with Luau.
- [Engine overview](engine.md), [Generated types](types.md) and [Building games](building.md).
- [Studio IPC](ipc.md): drive Studio from other programs.

## For developers

- [For developers](dev/index.md): how the engine is built, how classes inherit, and how to add your own.

## Screenshots

![Shade Studio playing a scene: a boat crosses the ocean and leaves a foam wake](images/studio-ocean.jpg)
*Studio running a scene in Play mode, with the Explorer and Assets panels.*

![A boat seen from behind, leaving a white wake across blue water](images/boat-wake.jpg)
*Voxel water with Gerstner waves, buoyancy and foam from the boat's hull and propwash.*

![The shader graph editor showing a lava shader made of noise, gradient and multiply nodes](images/shader-graph.jpg)
*The shader graph editor. Graph shaders compile as you edit and update the parts that use them.*

![The sound graph editor showing a drum and synth patch with a scope and parameters](images/sound-graph.jpg)
*The sound graph editor, with live preview, a scope and parameters that scripts can change.*

## Disclaimer

Shade is an independent project. It is not affiliated with, endorsed by or sponsored by Roblox Corporation in any official capacity. Its scripting API and Studio are modelled on Roblox's so that developers who know them feel at home, but Shade is a separate engine: games made with it are standalone programs designed to be sold on Steam and other platforms. Roblox is a trademark of Roblox Corporation.
