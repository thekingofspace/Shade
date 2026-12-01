Connects two sound instances.

A wire carries sound from `SourceInstance` to `TargetInstance`. The source is a SoundEmitter or a modifier; the target is a modifier or a SoundOutput. The wire can sit anywhere in the game tree. A source can have several wires, which splits the sound into several paths. A wire with a missing or destroyed end does nothing. Wires are read again every frame, so you can rewire while a sound plays.

## Properties

### SourceInstance

Where the sound comes from.

### TargetInstance

Where the sound goes.
