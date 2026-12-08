# Class reference

Every instance class in Shade has a page here. There are 150 classes. The pages are generated from the engine's class registry and the Luau type definitions, so they always match the engine.

A class page lists only the members that class declares itself. Everything a class inherits is listed on the page of the class that declares it; follow the **Inherits** line at the top of each page. In type annotations, `Instance` means [BaseInstance](BaseInstance.md).

See [Generated types](../../types.md#class-reference) for how the pages are made and how to add descriptions.

## Core

| Class | Kind | Summary |
| --- | --- | --- |
| [BaseInstance](BaseInstance.md) | Abstract | The base class of every instance: everything on this page works on parts, scripts, GUI objects and services alike. |
| [DataModel](DataModel.md) | Engine-made | The root of the instance tree. Scripts reach it through the `game` global. |

## Services

| Class | Kind | Summary |
| --- | --- | --- |
| [AssetService](AssetService.md) | Service (Shared) | AssetService gives scripts access to files in the project's `assets/` folder. |
| [BuildService](BuildService.md) | Service (Server) | BuildService connects a running game or server to the program that hosts it, when the build is a [shared library](../../hosting.md). |
| [CollectionService](CollectionService.md) | Service (Shared) | CollectionService finds instances by tag and tells you when tagged instances enter or leave the game. |
| [ConnectionService](ConnectionService.md) | Service (Shared) | ConnectionService connects game clients to a server and moves data over channels. |
| [DataStoreService](DataStoreService.md) | Service (Shared) | DataStoreService saves key-value data to disk so it survives restarts. |
| [DebrisService](DebrisService.md) | Service (Shared) | DebrisService cleans things up for you, either after a delay or all at once from a collection. |
| [EnvironmentService](EnvironmentService.md) | Service (Shared) | EnvironmentService reads environment values: named strings, such as API keys, that are stored encrypted in `environment.shadeenv`. |
| [FileStorage](FileStorage.md) | Service (Game) | An instance tree whose contents stay on disk: nothing in it is loaded, and every access reads the instance from disk again. |
| [GameModuleService](GameModuleService.md) | Service (Shared) | GameModuleService holds [ModuleScripts](ModuleScript.md) shared by the client and the server. |
| [GameScriptService](GameScriptService.md) | Service (Game) | GameScriptService holds the client's [Scripts](Script.md). |
| [GameStorage](GameStorage.md) | Service (Game) | An in-memory store for instances you want ready to use instantly, without rendering them. |
| [GameUI](GameUI.md) | Service (Game) | GameUI holds the game's on-screen GUI. |
| [HttpService](HttpService.md) | Service (Shared) | HttpService sends HTTP requests to web servers and converts between Luau tables and JSON. |
| [LightingService](LightingService.md) | Service (Game) | LightingService controls how the scene is lit. |
| [LoadingService](LoadingService.md) | Service (Shared) | LoadingService holds Scripts that run as soon as the game opens, before the first scene loads. |
| [MemoryService](MemoryService.md) | Service (Shared) | MemoryService keeps named tables in memory that outlive scene switches. |
| [MessagingService](MessagingService.md) | Service (Shared) | MessagingService sends messages by topic, between scripts in the same process. |
| [NetworkingService](NetworkingService.md) | Service (Shared) | NetworkingService connects clients to a server and moves data between them. Deprecated: use ConnectionService. |
| [PhysicsService](PhysicsService.md) | Service (Game) | PhysicsService manages collision groups. |
| [PopupService](PopupService.md) | Service (Game) | PopupService shows notifications in their own small borderless windows, outside the game window. |
| [RenderedStorage](RenderedStorage.md) | Service (Game) | RenderedStorage holds parts that are ready to draw but hidden. |
| [RunService](RunService.md) | Service (Shared) | RunService fires events every frame, tells a script where it is running, and holds the display and window settings. |
| [SarService](SarService.md) | Service (Shared) | SarService loads mods packed as SAR files and holds the mods loaded in the current scene. See [Mods](../../mods.md). |
| [SceneService](SceneService.md) | Service (Shared) | SceneService lists the project's scenes and switches the client to another scene. |
| [ServerScriptService](ServerScriptService.md) | Service (Server) | ServerScriptService holds the server's [Scripts](Script.md), [ServerScripts](ServerScript.md) and [SpawnableScripts](SpawnableScript.md). |
| [ServiceInstance](ServiceInstance.md) | Abstract | The abstract base class of every service, such as [Workspace](Workspace.md) or [RunService](RunService.md). |
| [SoundService](SoundService.md) | Service (Game) | SoundService holds sounds that play flat, with no 3D position, such as music and interface sounds. |
| [TweenService](TweenService.md) | Service (Game) | TweenService animates instance properties smoothly over time. |
| [UserInputService](UserInputService.md) | Service (Game) | UserInputService reads keyboard, mouse and gamepad input, and controls the mouse cursor. |
| [VoxelService](VoxelService.md) | Service (Game) | Holds the voxel terrain of the current scene. |
| [Workspace](Workspace.md) | Service (Game) | Workspace holds the 3D world. |

## 3D

| Class | Kind | Summary |
| --- | --- | --- |
| [BasePart](BasePart.md) | Abstract | The abstract base class of every physical part: [Part](Part.md), [MeshPart](MeshPart.md) and [Union](Union.md). |
| [Camera](Camera.md) | Creatable | A point of view. |
| [EditableMesh](EditableMesh.md) | Creatable | A [MeshPart](MeshPart.md) whose triangles you edit from Luau. |
| [EffectMedium](EffectMedium.md) | Creatable | A box of space filled by a shader. |
| [Highlight](Highlight.md) | Creatable | Draws a colored fill and an outline over a part or every part in a model. |
| [InputSinkDetector](InputSinkDetector.md) | Creatable | Detects mouse hovers, clicks and drags on parts. |
| [LayerInstance](LayerInstance.md) | Creatable | A [Model](Model.md) inside an [OverlapBox](OverlapBox.md) that holds one layer of the world: the base layer, or a cut-out that shows only inside its region. |
| [Material](Material.md) | Creatable | A reusable surface look: color, roughness, metalness, glow, glass, texture maps or a custom shader. |
| [MeshPart](MeshPart.md) | Creatable | A part drawn with a mesh from an FBX file. |
| [Model](Model.md) | Creatable | A container that groups parts so they can be moved, scaled and measured as one. |
| [NaniteGroup](NaniteGroup.md) | Creatable | A [Model](Model.md) that draws its parts with less detail the farther they are from one tracked part, for large maps. |
| [OverlapBox](OverlapBox.md) | Creatable | A [Model](Model.md) that stacks layers of a world in the same space and decides, point by point, which layer shows. |
| [Part](Part.md) | Creatable | The basic building block: a block, ball, cylinder or wedge. |
| [PhysicsObject](PhysicsObject.md) | Creatable | Tunes how a part moves in physics. |
| [Shadable](Shadable.md) | Creatable | Draws a shader on top of a part or a GUI object, without replacing its own look. |
| [Texture](Texture.md) | Creatable | Overrides a part's surface maps. |
| [Trail](Trail.md) | Creatable | A ribbon left behind a moving part. |
| [Union](Union.md) | Engine-made | Several parts combined into one, made with Union on Studio's Modelling tab (Separate undoes it). |
| [Weld](Weld.md) | Creatable | Holds two parts at a fixed offset from each other. |

## UI

| Class | Kind | Summary |
| --- | --- | --- |
| [BillboardGui](BillboardGui.md) | Creatable | A layer drawn in the world at an adornee, always facing the camera. |
| [CanvasGroup](CanvasGroup.md) | Creatable | A container that tints and fades everything inside it at once. |
| [EditableImage](EditableImage.md) | Creatable | An [ImageLabel](ImageLabel.md) whose pixels you draw from Luau. |
| [EffectMedium2D](EffectMedium2D.md) | Creatable | Draws a volume shader inside a GUI rectangle: smoke, fire or magic in your UI. |
| [Frame](Frame.md) | Creatable | A plain rectangle. |
| [GuiBase2d](GuiBase2d.md) | Abstract | The abstract base of every GUI class: layers and GuiObjects. |
| [GuiObject](GuiObject.md) | Abstract | The abstract base of every visible GUI object. |
| [ImageLabel](ImageLabel.md) | Creatable | Draws an image. |
| [LayerCollector](LayerCollector.md) | Abstract | The abstract base of the layer classes: [ScreenGui](ScreenGui.md), [BillboardGui](BillboardGui.md), [SurfaceGui](SurfaceGui.md) and [PluginWidget](PluginWidget.md). |
| [ScreenGui](ScreenGui.md) | Creatable | A layer that covers the whole game view. |
| [ScrollingFrame](ScrollingFrame.md) | Creatable | A frame whose content can be larger than the frame and scrolled. |
| [SurfaceGui](SurfaceGui.md) | Creatable | A layer drawn flat on one face of a part. |
| [TextLabel](TextLabel.md) | Creatable | Draws text. |
| [UIAspectRatioConstraint](UIAspectRatioConstraint.md) | Creatable | Keeps its parent at a fixed width to height ratio. |
| [UIComponent](UIComponent.md) | Abstract | The abstract base of every GUI modifier. |
| [UICorner](UICorner.md) | Creatable | Rounds the corners of its parent. |
| [UIGradient](UIGradient.md) | Creatable | Colors its parent's background with a gradient. |
| [UIGridLayout](UIGridLayout.md) | Creatable | Places its siblings in a grid of equal cells. |
| [UILayout](UILayout.md) | Abstract | The abstract base of [UIListLayout](UIListLayout.md) and [UIGridLayout](UIGridLayout.md). |
| [UIListLayout](UIListLayout.md) | Creatable | Places its siblings in a row or a column. |
| [UIPadding](UIPadding.md) | Creatable | Adds space between the edges of its parent and the parent's content. |
| [UIScale](UIScale.md) | Creatable | Scales its parent and everything inside it. |
| [UISink](UISink.md) | Creatable | Makes its parent interactive. |
| [UISizeConstraint](UISizeConstraint.md) | Creatable | Keeps its parent's pixel size between a minimum and a maximum. |
| [UIStroke](UIStroke.md) | Creatable | Draws an outline around its parent's box, or around the text of a [TextLabel](TextLabel.md). |
| [UITextSizeConstraint](UITextSizeConstraint.md) | Creatable | Limits the text size that `TextScaled` may pick. |
| [VideoFrame](VideoFrame.md) | Creatable | Plays a video file inside a GUI. |
| [ViewportFrame](ViewportFrame.md) | Creatable | Shows 3D parts inside a GUI. |

## Scripting

| Class | Kind | Summary |
| --- | --- | --- |
| [AssetReference](AssetReference.md) | Creatable | Points at one asset file. It does nothing at runtime: scripts read its `Asset` to get the file, and exporting a [SarFolder](SarFolder.md) packs the file into the SAR. See [Mods](../../mods.md). |
| [BaseScript](BaseScript.md) | Abstract | The abstract base class of [Script](Script.md), [ModuleScript](ModuleScript.md) and [BehaviourScript](BehaviourScript.md): every kind of instance that holds Luau code. |
| [BehaviourScript](BehaviourScript.md) | Creatable | A script you attach to instances: every instance whose `Behaviour` points at it gets its own run of the code and its own copy of the exposed fields. |
| [ModuleScript](ModuleScript.md) | Creatable | Code that runs once, the first time it is required, and returns one value that every `require` of it then shares. |
| [SarFolder](SarFolder.md) | Creatable | A [Folder](Folder.md) that is the root of a mod. Studio exports it as a SAR file that games load with [SarService](SarService.md). See [Mods](../../mods.md). |
| [Script](Script.md) | Creatable | Code that runs by itself. |
| [ServerScript](ServerScript.md) | Creatable | Server code that runs on its own thread, in parallel with the rest of the server. |
| [SpawnableScript](SpawnableScript.md) | Creatable | Server code that runs on a new thread each time it is launched. |

## Lighting

| Class | Kind | Summary |
| --- | --- | --- |
| [Atmosphere](Atmosphere.md) | Creatable | Distance fog and the haze on the sky. |
| [BlurEffect](BlurEffect.md) | Creatable | Blurs the volume's parts. |
| [CelShadingEffect](CelShadingEffect.md) | Creatable | Flattens shading into a few bands of brightness, like cel animation. |
| [Clouds](Clouds.md) | Creatable | One cloud layer on the sky dome. |
| [ColorGradeEffect](ColorGradeEffect.md) | Creatable | Color grading for the volume's parts only, with the same settings as [PostProcessing](PostProcessing.md). |
| [FogVolume](FogVolume.md) | Creatable | A box of local fog: a misty valley, a smoky room, a cave. Lights with `Volumetric` on shine visible beams through it. |
| [LensFlare](LensFlare.md) | Creatable | Draws a lens flare when a light is on screen: a glow around the light and, depending on `Style`, a star or a streak plus a row of colored ghosts along the line through the center of the screen. |
| [Light](Light.md) | Abstract | The abstract base class of part lights: [PointLight](PointLight.md), [SpotLight](SpotLight.md), [SurfaceLight](SurfaceLight.md) and [PartLight](PartLight.md). |
| [LightManager](LightManager.md) | Creatable | Global settings for every part light and for the ambient light, and the master switches for every expensive lighting and effect feature. |
| [LightTexture](LightTexture.md) | Creatable | Projects an image through a light, like a gobo or a cookie: window frames, leaves, a flashlight lens, caustics. |
| [OutlineEffect](OutlineEffect.md) | Creatable | Draws lines around the visible silhouette of the volume's parts and along their creases, like ink lines in a cartoon. |
| [PartLight](PartLight.md) | Creatable | Makes the whole part a light source. |
| [PixelateEffect](PixelateEffect.md) | Creatable | Shows the volume's parts as large pixels. |
| [PointLight](PointLight.md) | Creatable | Light from the part's center in every direction. |
| [PostEffect](PostEffect.md) | Abstract | The abstract base of every effect inside a [PostProcessingVolume](PostProcessingVolume.md). |
| [PostProcessing](PostProcessing.md) | Creatable | Color grading and lens effects for the whole screen. |
| [PostProcessingVolume](PostProcessingVolume.md) | Creatable | Applies screen effects only to the pixels drawn by a group of parts, for example a cartoon look on one model while the rest of the scene stays realistic. It has no position or size: the parts decide where the effects show. |
| [PosterizeEffect](PosterizeEffect.md) | Creatable | Reduces each color channel to a few levels, for a printed or retro look. |
| [ReflectionProbe](ReflectionProbe.md) | Creatable | Captures the surroundings at a point and uses them as the reflections of every surface inside a box, so shiny and metallic parts reflect the room they are in instead of the sky. |
| [ShaderEffect](ShaderEffect.md) | Creatable | Runs your own post shader on the volume's parts. |
| [SkyImage](SkyImage.md) | Creatable | Replaces the generated sky with your own images. |
| [Skybox](Skybox.md) | Creatable | The container for the sky. |
| [SpotLight](SpotLight.md) | Creatable | A cone of light from the part's center toward one of its faces. |
| [SurfaceLight](SurfaceLight.md) | Creatable | Light from one whole face of the part, shaped like that face. |
| [TimeOfDay](TimeOfDay.md) | Creatable | The clock, the sun, the moon, the stars and the sky colors. |
| [VolumetricClouds](VolumetricClouds.md) | Creatable | Thick 3D clouds in the world that you can fly into and through. |

## Animation

| Class | Kind | Summary |
| --- | --- | --- |
| [Animation](Animation.md) | Creatable | Points at an animation file. |
| [AnimationController](AnimationController.md) | Creatable | Marks a [Model](Model.md) as animatable and holds its [Animator](Animator.md). |
| [Animator](Animator.md) | Creatable | Loads and plays animations on the rig. |
| [Bone](Bone.md) | Creatable | A joint in a rig. |

## Sound

| Class | Kind | Summary |
| --- | --- | --- |
| [Sound](Sound.md) | Creatable | Plays an audio file directly. |
| [SoundBehaviour](SoundBehaviour.md) | Creatable | Sets how much its parent blocks sound when [sound occlusion](../sound.md#sound-occlusion) is on (`SoundService.SoundOcclusion`). |
| [SoundChorus](SoundChorus.md) | Creatable | Thickens the sound with slightly delayed, moving copies. |
| [SoundCompressor](SoundCompressor.md) | Creatable | Evens out loud and quiet parts. |
| [SoundDistortion](SoundDistortion.md) | Creatable | Saturates and clips the sound. |
| [SoundEcho](SoundEcho.md) | Creatable | Repeats the sound after a delay. |
| [SoundEmitter](SoundEmitter.md) | Creatable | Plays an audio file into a wire graph. |
| [SoundEqualizer](SoundEqualizer.md) | Creatable | A three-band equalizer. |
| [SoundGain](SoundGain.md) | Creatable | Changes the volume. |
| [SoundHighPass](SoundHighPass.md) | Creatable | Lets high frequencies through and cuts low ones, for thin sound. |
| [SoundLowPass](SoundLowPass.md) | Creatable | Lets low frequencies through and cuts high ones, for muffled sound. |
| [SoundModifier](SoundModifier.md) | Abstract | The abstract base of every sound effect. |
| [SoundOutput](SoundOutput.md) | Creatable | The end of a wire path: where a [SoundEmitter](SoundEmitter.md)'s sound is heard. |
| [SoundPan](SoundPan.md) | Creatable | Moves the sound between the left and right speakers. |
| [SoundPitch](SoundPitch.md) | Creatable | Changes the playback speed, and with it the pitch. |
| [SoundReverb](SoundReverb.md) | Creatable | Adds room reverb. |
| [SoundTremolo](SoundTremolo.md) | Creatable | Pulses the volume up and down. |
| [Wire](Wire.md) | Creatable | Connects two sound instances. |
| [WiredSound](WiredSound.md) | Creatable | Plays a sound graph. |

## Voxels

| Class | Kind | Summary |
| --- | --- | --- |
| [BladeModifier](BladeModifier.md) | Creatable | Grows grass or other blades on a chunk's surface. |
| [TerrainGenerator](TerrainGenerator.md) | Creatable | Generates voxel terrain from a terrain graph (a `.shadterrain` asset made in Studio's node editor). See the [Terrain graphs](../../terrain-graphs.md) guide for the editor and every node. |
| [VoxelChunk](VoxelChunk.md) | Creatable | A shape to draw. |
| [VoxelGraph](VoxelGraph.md) | Creatable | Describes how chunks connect and which materials go where. |
| [VoxelModifier](VoxelModifier.md) | Abstract | The abstract base of the instances that change how a voxel chunk's surface looks: [WaveModifier](WaveModifier.md) turns it into water and [BladeModifier](BladeModifier.md) grows blades on it. |
| [WaveModifier](WaveModifier.md) | Creatable | Makes a chunk's surface move like water. |

## Utility

| Class | Kind | Summary |
| --- | --- | --- |
| [FileAsset](FileAsset.md) | Engine-made | A file from the `assets/` folder that isn't a model, such as an image or a sound. |
| [FileDirectory](FileDirectory.md) | Engine-made | A folder inside `assets/`, returned when you look up a directory in [FileStorage](FileStorage.md) or in another FileDirectory. |
| [Folder](Folder.md) | Creatable | A plain container for organizing instances. |
| [SyncFolder](SyncFolder.md) | Creatable | A [Folder](Folder.md) whose scripts are stored in a project folder you choose, and kept in sync with that folder by Studio. |

## Studio

| Class | Kind | Summary |
| --- | --- | --- |
| [PluginGUI](PluginGUI.md) | Service (Studio) | PluginGUI holds the windows that Studio [plugins](../../plugins.md) draw into. |
| [PluginWidget](PluginWidget.md) | Engine-made | A Studio window that a plugin draws GUI into. |
| [SelectionService](SelectionService.md) | Service (Studio) | SelectionService reads and changes what is selected in Studio's Explorer and viewport. |

## Inheritance tree

- [BaseInstance](BaseInstance.md) *(abstract)*
  - [Animation](Animation.md)
  - [AnimationController](AnimationController.md)
  - [Animator](Animator.md)
  - [AssetReference](AssetReference.md)
  - [Atmosphere](Atmosphere.md)
  - [BasePart](BasePart.md) *(abstract)*
    - [MeshPart](MeshPart.md)
      - [EditableMesh](EditableMesh.md)
    - [Part](Part.md)
    - [Union](Union.md)
  - [BaseScript](BaseScript.md) *(abstract)*
    - [BehaviourScript](BehaviourScript.md)
    - [ModuleScript](ModuleScript.md)
    - [Script](Script.md)
    - [ServerScript](ServerScript.md)
    - [SpawnableScript](SpawnableScript.md)
  - [Bone](Bone.md)
  - [Camera](Camera.md)
  - [Clouds](Clouds.md)
  - [DataModel](DataModel.md)
  - [EffectMedium](EffectMedium.md)
  - [FileAsset](FileAsset.md)
  - [FileDirectory](FileDirectory.md)
  - [FogVolume](FogVolume.md)
  - [Folder](Folder.md)
    - [SarFolder](SarFolder.md)
    - [SyncFolder](SyncFolder.md)
  - [GuiBase2d](GuiBase2d.md) *(abstract)*
    - [GuiObject](GuiObject.md) *(abstract)*
      - [CanvasGroup](CanvasGroup.md)
      - [EffectMedium2D](EffectMedium2D.md)
      - [Frame](Frame.md)
      - [ImageLabel](ImageLabel.md)
        - [EditableImage](EditableImage.md)
      - [ScrollingFrame](ScrollingFrame.md)
      - [TextLabel](TextLabel.md)
      - [VideoFrame](VideoFrame.md)
      - [ViewportFrame](ViewportFrame.md)
    - [LayerCollector](LayerCollector.md) *(abstract)*
      - [BillboardGui](BillboardGui.md)
      - [PluginWidget](PluginWidget.md)
      - [ScreenGui](ScreenGui.md)
      - [SurfaceGui](SurfaceGui.md)
  - [Highlight](Highlight.md)
  - [InputSinkDetector](InputSinkDetector.md)
  - [LensFlare](LensFlare.md)
  - [Light](Light.md) *(abstract)*
    - [PartLight](PartLight.md)
    - [PointLight](PointLight.md)
    - [SpotLight](SpotLight.md)
    - [SurfaceLight](SurfaceLight.md)
  - [LightManager](LightManager.md)
  - [LightTexture](LightTexture.md)
  - [Material](Material.md)
  - [Model](Model.md)
    - [LayerInstance](LayerInstance.md)
    - [NaniteGroup](NaniteGroup.md)
    - [OverlapBox](OverlapBox.md)
  - [PhysicsObject](PhysicsObject.md)
  - [PostEffect](PostEffect.md) *(abstract)*
    - [BlurEffect](BlurEffect.md)
    - [CelShadingEffect](CelShadingEffect.md)
    - [ColorGradeEffect](ColorGradeEffect.md)
    - [OutlineEffect](OutlineEffect.md)
    - [PixelateEffect](PixelateEffect.md)
    - [PosterizeEffect](PosterizeEffect.md)
    - [ShaderEffect](ShaderEffect.md)
  - [PostProcessing](PostProcessing.md)
  - [PostProcessingVolume](PostProcessingVolume.md)
  - [ReflectionProbe](ReflectionProbe.md)
  - [ServiceInstance](ServiceInstance.md) *(abstract)*
    - [AssetService](AssetService.md)
    - [BuildService](BuildService.md)
    - [CollectionService](CollectionService.md)
    - [ConnectionService](ConnectionService.md)
    - [DataStoreService](DataStoreService.md)
    - [DebrisService](DebrisService.md)
    - [EnvironmentService](EnvironmentService.md)
    - [FileStorage](FileStorage.md)
    - [GameModuleService](GameModuleService.md)
    - [GameScriptService](GameScriptService.md)
    - [GameStorage](GameStorage.md)
    - [GameUI](GameUI.md)
    - [HttpService](HttpService.md)
    - [LightingService](LightingService.md)
    - [LoadingService](LoadingService.md)
    - [MemoryService](MemoryService.md)
    - [MessagingService](MessagingService.md)
    - [NetworkingService](NetworkingService.md)
    - [PhysicsService](PhysicsService.md)
    - [PluginGUI](PluginGUI.md)
    - [PopupService](PopupService.md)
    - [RenderedStorage](RenderedStorage.md)
    - [RunService](RunService.md)
    - [SarService](SarService.md)
    - [SceneService](SceneService.md)
    - [SelectionService](SelectionService.md)
    - [ServerScriptService](ServerScriptService.md)
    - [SoundService](SoundService.md)
    - [TweenService](TweenService.md)
    - [UserInputService](UserInputService.md)
    - [VoxelService](VoxelService.md)
    - [Workspace](Workspace.md)
  - [Shadable](Shadable.md)
  - [SkyImage](SkyImage.md)
  - [Skybox](Skybox.md)
  - [Sound](Sound.md)
  - [SoundBehaviour](SoundBehaviour.md)
  - [SoundEmitter](SoundEmitter.md)
  - [SoundModifier](SoundModifier.md) *(abstract)*
    - [SoundChorus](SoundChorus.md)
    - [SoundCompressor](SoundCompressor.md)
    - [SoundDistortion](SoundDistortion.md)
    - [SoundEcho](SoundEcho.md)
    - [SoundEqualizer](SoundEqualizer.md)
    - [SoundGain](SoundGain.md)
    - [SoundHighPass](SoundHighPass.md)
    - [SoundLowPass](SoundLowPass.md)
    - [SoundPan](SoundPan.md)
    - [SoundPitch](SoundPitch.md)
    - [SoundReverb](SoundReverb.md)
    - [SoundTremolo](SoundTremolo.md)
  - [SoundOutput](SoundOutput.md)
  - [TerrainGenerator](TerrainGenerator.md)
  - [Texture](Texture.md)
  - [TimeOfDay](TimeOfDay.md)
  - [Trail](Trail.md)
  - [UIComponent](UIComponent.md) *(abstract)*
    - [UIAspectRatioConstraint](UIAspectRatioConstraint.md)
    - [UICorner](UICorner.md)
    - [UIGradient](UIGradient.md)
    - [UILayout](UILayout.md) *(abstract)*
      - [UIGridLayout](UIGridLayout.md)
      - [UIListLayout](UIListLayout.md)
    - [UIPadding](UIPadding.md)
    - [UIScale](UIScale.md)
    - [UISink](UISink.md)
    - [UISizeConstraint](UISizeConstraint.md)
    - [UIStroke](UIStroke.md)
    - [UITextSizeConstraint](UITextSizeConstraint.md)
  - [VolumetricClouds](VolumetricClouds.md)
  - [VoxelChunk](VoxelChunk.md)
  - [VoxelGraph](VoxelGraph.md)
  - [VoxelModifier](VoxelModifier.md) *(abstract)*
    - [BladeModifier](BladeModifier.md)
    - [WaveModifier](WaveModifier.md)
  - [Weld](Weld.md)
  - [Wire](Wire.md)
  - [WiredSound](WiredSound.md)
