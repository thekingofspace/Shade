Shows the volume's parts as large pixels.

The screen is cut into squares of `PixelSize` pixels, lined up with the corner of the view. Each square shows the average color of the volume's visible pixels inside it, sampled at up to 16 points. Only the volume's own pixels change and only its own pixels are averaged, so the outline of the parts stays sharp and nothing behind them bleeds in.

## Properties

### PixelSize

Size of a square in screen pixels (1 to 64). 1 skips the effect.
