Blurs the volume's parts.

Each pixel is averaged with 32 samples spread over a disc of `Radius` pixels. Only the volume's own visible pixels are sampled, so the parts look soft inside while their outline stays sharp and the background never smears into them.

## Properties

### Radius

Blur radius in screen pixels (0 to 32). Below 0.5 the effect is skipped.
