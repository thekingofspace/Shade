# SoundModifier

The abstract base of every sound effect.

- **Inherits:** [BaseInstance](BaseInstance.md) › **SoundModifier**
- **Inherited by:** [SoundChorus](SoundChorus.md), [SoundCompressor](SoundCompressor.md), [SoundDistortion](SoundDistortion.md), [SoundEcho](SoundEcho.md), [SoundEqualizer](SoundEqualizer.md), [SoundGain](SoundGain.md), [SoundHighPass](SoundHighPass.md), [SoundLowPass](SoundLowPass.md), [SoundPan](SoundPan.md), [SoundPitch](SoundPitch.md), [SoundReverb](SoundReverb.md), [SoundTremolo](SoundTremolo.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Use a modifier in one of two ways:

- As a child of a [Sound](Sound.md) or [WiredSound](WiredSound.md). Children apply in child order.
- In a [SoundEmitter](SoundEmitter.md)'s wire path, between the emitter and a SoundOutput.

Each modifier processes the left and right channels. Changing a modifier property takes effect while the sound plays. Any change to a modifier fires `Changed` with the name `"Settings"`, not the property's own name.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on SoundModifier too. They are listed on those pages and not repeated here. SoundModifier adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When false, the sound passes through unchanged. |

## See also

- [Audio › SoundModifier](../sound.md#soundmodifier)
