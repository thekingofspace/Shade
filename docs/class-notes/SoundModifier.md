The abstract base of every sound effect.

Use a modifier in one of two ways:

- As a child of a [Sound](Sound.md) or [WiredSound](WiredSound.md). Children apply in child order.
- In a [SoundEmitter](SoundEmitter.md)'s wire path, between the emitter and a SoundOutput.

Each modifier processes the left and right channels. Changing a modifier property takes effect while the sound plays. Any change to a modifier fires `Changed` with the name `"Settings"`, not the property's own name.

## Properties

### Enabled

When false, the sound passes through unchanged.
