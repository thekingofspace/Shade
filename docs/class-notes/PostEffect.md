The abstract base of every effect inside a [PostProcessingVolume](PostProcessingVolume.md).

Put effects directly inside a volume. They apply in child order to the pixels the volume covers, each one to the result of the one before, so an outline followed by a blur gives a soft outline while a blur followed by an outline gives a sharp one. Effects anywhere else do nothing.

## Properties

### Enabled

When `false`, the effect is skipped.

### Intensity

How much of the effect to blend in (0 to 1). 0 skips it.
