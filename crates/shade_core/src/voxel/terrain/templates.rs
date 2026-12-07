use super::graph::TerrainGraph;

pub const TEMPLATES: &[(&str, &str)] = &[
    ("Blank", "A heightfield from fractal noise with one material."),
    ("Rolling Hills", "Soft hills with three kinds of grass, flowers and still lakes in the hollows."),
    ("Island", "A beach-ringed island with a peak, rolling ocean waves and surf."),
    ("Mountains", "Ridged eroded mountains with snow caps, caves and a river with banks."),
];

struct Builder {
    graph: TerrainGraph,
}

impl Builder {
    fn new() -> Self {
        Self { graph: TerrainGraph::empty() }
    }

    fn node(&mut self, kind: &str, x: f32, y: f32) -> u32 {
        self.graph.add_node(kind, [x, y])
    }

    fn link(&mut self, from: u32, output: &str, to: u32, input: &str) {
        self.graph.connect(from, output, to, input);
    }

    fn num(&mut self, node: u32, key: &str, value: f32) {
        self.graph.set_number(node, key, value);
    }

    fn vec(&mut self, node: u32, key: &str, value: [f32; 3]) {
        self.graph.set_vector(node, key, value);
    }

    fn text(&mut self, node: u32, key: &str, value: &str) {
        self.graph.set_text(node, key, value);
    }

    fn material(&mut self, name: &str, color: [f32; 3], roughness: f32, x: f32, y: f32) -> u32 {
        let node = self.node("Material", x, y);
        self.vec(node, "Color", color);
        self.num(node, "Roughness", roughness);
        if !name.is_empty() {
            self.text(node, "Name", name);
        }
        node
    }

    fn layer(&mut self, base: u32, layer: u32, mask: (u32, &str), blend: f32, x: f32, y: f32) -> u32 {
        let node = self.node("Material Layer", x, y);
        self.link(base, "Material", node, "Base");
        self.link(layer, "Material", node, "Layer");
        self.link(mask.0, mask.1, node, "Mask");
        self.num(node, "Blend", blend);
        node
    }

    fn mask_product(&mut self, a: (u32, &str), b: (u32, &str), x: f32, y: f32) -> u32 {
        let node = self.node("Combine Masks", x, y);
        self.link(a.0, a.1, node, "A");
        self.link(b.0, b.1, node, "B");
        node
    }

    fn grass(&mut self, x: f32, y: f32, settings: &[(&str, f32)], colors: [[f32; 3]; 2], style: &str) -> u32 {
        let node = self.node("Grass", x, y);
        for (key, value) in settings {
            self.num(node, key, *value);
        }
        self.vec(node, "Color", colors[0]);
        self.vec(node, "TipColor", colors[1]);
        self.text(node, "Style", style);
        node
    }
}

pub fn template(name: &str) -> TerrainGraph {
    match name {
        "Rolling Hills" => hills(),
        "Island" => island(),
        "Mountains" => mountains(),
        _ => TerrainGraph::new(),
    }
}

pub fn hills() -> TerrainGraph {
    let mut b = Builder::new();
    let noise = b.node("FBM", 0.0, 0.0);
    b.num(noise, "Scale", 260.0);
    b.num(noise, "Octaves", 5.0);
    b.num(noise, "Seed", 3.0);
    let amplitude = b.node("Multiply", 240.0, 0.0);
    b.num(amplitude, "B", 22.0);
    b.link(noise, "Value", amplitude, "A");
    let lift = b.node("Add", 440.0, 0.0);
    b.num(lift, "B", 4.0);
    b.link(amplitude, "Result", lift, "A");
    let soften = b.node("Blur Height", 640.0, 0.0);
    b.num(soften, "Radius", 4.0);
    b.link(lift, "Result", soften, "Height");
    let ground = b.node("Heightfield", 880.0, 0.0);
    b.link(soften, "Height", ground, "Height");
    let look = b.node("Water Look", 640.0, 260.0);
    b.vec(look, "ShallowColor", [0.28, 0.6, 0.52]);
    b.vec(look, "DeepColor", [0.04, 0.16, 0.2]);
    b.num(look, "Clarity", 5.0);
    b.num(look, "Whitecaps", 0.0);
    b.num(look, "ShoreFoam", 0.4);
    let ripples = b.node("Wave Layer", 640.0, 520.0);
    b.num(ripples, "Amplitude", 0.08);
    b.num(ripples, "Wavelength", 5.0);
    b.num(ripples, "Speed", 1.5);
    b.num(ripples, "Detail", 3.0);
    let lake = b.node("Lake", 880.0, 260.0);
    b.link(soften, "Height", lake, "Height");
    b.num(lake, "MaxLevel", 3.0);
    b.num(lake, "MinDepth", 0.4);
    b.vec(lake, "Color", [0.12, 0.32, 0.3]);
    b.link(look, "Look", lake, "Look");
    b.link(ripples, "Waves", lake, "Waves");
    let grass = b.material("", [0.3, 0.52, 0.2], 0.95, 1120.0, -200.0);
    let rock = b.material("", [0.45, 0.43, 0.4], 0.9, 1120.0, -60.0);
    let sand = b.material("", [0.76, 0.68, 0.5], 0.95, 1120.0, 80.0);
    let dirt = b.material("", [0.36, 0.27, 0.18], 1.0, 1120.0, 220.0);
    let slope = b.node("Slope", 1120.0, 380.0);
    b.link(ground, "Shape", slope, "Shape");
    b.num(slope, "MaxAngle", 34.0);
    b.num(slope, "Falloff", 6.0);
    let wet = b.node("Blur Height", 1120.0, 520.0);
    b.link(lake, "Mask", wet, "Height");
    b.num(wet, "Radius", 6.0);
    let shore = b.node("Smoothstep", 1120.0, 640.0);
    b.num(shore, "Edge0", 0.02);
    b.num(shore, "Edge1", 0.18);
    b.link(wet, "Height", shore, "Value");
    let depth = b.node("Depth Below Surface", 1120.0, 720.0);
    b.link(ground, "Shape", depth, "Shape");
    b.num(depth, "Min", 2.5);
    b.num(depth, "Max", 10000.0);
    b.num(depth, "Falloff", 0.0);
    let grassy = b.layer(rock, grass, (slope, "Mask"), 2.0, 1400.0, -100.0);
    let sandy = b.layer(grassy, sand, (shore, "Result"), 1.5, 1640.0, 0.0);
    let earthy = b.layer(sandy, dirt, (depth, "Mask"), 0.0, 1880.0, 100.0);
    let dry = b.node("Invert Mask", 1400.0, 620.0);
    b.link(shore, "Result", dry, "Mask");
    let meadow = b.mask_product((slope, "Mask"), (dry, "Mask"), 1640.0, 560.0);
    let tufts = b.node("Noise Mask", 1400.0, 820.0);
    b.num(tufts, "Scale", 36.0);
    b.num(tufts, "Threshold", 0.15);
    b.num(tufts, "Seed", 11.0);
    let tall_mask = b.mask_product((meadow, "Mask"), (tufts, "Mask"), 1640.0, 760.0);
    let blooms = b.node("Noise Mask", 1400.0, 1020.0);
    b.num(blooms, "Scale", 18.0);
    b.num(blooms, "Threshold", 0.2);
    b.num(blooms, "Falloff", 0.15);
    b.num(blooms, "Seed", 29.0);
    let flower_mask = b.mask_product((meadow, "Mask"), (blooms, "Mask"), 1640.0, 960.0);
    let petal_noise = b.node("Value Noise", 1400.0, 1220.0);
    b.num(petal_noise, "Scale", 9.0);
    b.num(petal_noise, "Seed", 5.0);
    let petal_t = b.node("Remap", 1640.0, 1160.0);
    b.link(petal_noise, "Value", petal_t, "Value");
    let petal_a = b.node("Constant Color", 1640.0, 1360.0);
    b.vec(petal_a, "Color", [1.6, 0.55, 0.9]);
    let petal_b = b.node("Constant Color", 1640.0, 1480.0);
    b.vec(petal_b, "Color", [1.7, 1.5, 0.35]);
    let petals = b.node("Lerp", 1880.0, 1300.0);
    b.link(petal_a, "Color", petals, "A");
    b.link(petal_b, "Color", petals, "B");
    b.link(petal_t, "Result", petals, "T");
    let height_noise = b.node("Perlin Noise", 1400.0, 1620.0);
    b.num(height_noise, "Scale", 20.0);
    let height_scale = b.node("Remap", 1640.0, 1620.0);
    b.link(height_noise, "Value", height_scale, "Value");
    b.num(height_scale, "OutMin", 0.6);
    b.num(height_scale, "OutMax", 1.5);
    let short = b.grass(1880.0, 400.0, &[("Density", 9.0), ("Height", 0.9), ("HeightVariation", 0.5), ("Width", 0.08), ("MaxSlope", 40.0), ("ColorVariation", 0.35)], [[0.2, 0.42, 0.11], [0.5, 0.72, 0.28]], "Blade");
    b.link(meadow, "Mask", short, "Mask");
    let tall = b.grass(1880.0, 760.0, &[("Density", 4.0), ("Height", 2.4), ("HeightVariation", 0.35), ("Width", 0.11), ("Stiffness", 0.3), ("Seed", 7.0)], [[0.24, 0.4, 0.12], [0.72, 0.74, 0.36]], "Blade");
    b.link(tall_mask, "Mask", tall, "Mask");
    b.link(height_scale, "Result", tall, "HeightScale");
    let flowers = b.grass(2120.0, 960.0, &[("Density", 3.0), ("Height", 0.9), ("HeightVariation", 0.3), ("Width", 0.09), ("ColorVariation", 0.1), ("Seed", 13.0)], [[0.25, 0.45, 0.15], [0.95, 0.85, 0.9]], "Cross");
    b.link(flower_mask, "Mask", flowers, "Mask");
    b.link(petals, "Result", flowers, "Tint");
    let output = b.node("Terrain Output", 2400.0, 200.0);
    b.link(ground, "Shape", output, "Density");
    b.link(earthy, "Material", output, "Material");
    b.link(lake, "Water", output, "Water");
    b.link(short, "Grass", output, "Grass1");
    b.link(tall, "Grass", output, "Grass2");
    b.link(flowers, "Grass", output, "Grass3");
    b.graph
}

pub fn island() -> TerrainGraph {
    let mut b = Builder::new();
    let position = b.node("Position", 0.0, 0.0);
    let flat = b.node("Combine Vector", 220.0, 0.0);
    b.link(position, "X", flat, "X");
    b.link(position, "Z", flat, "Z");
    let warp = b.node("Domain Warp", 440.0, 0.0);
    b.link(flat, "Vector", warp, "Position");
    b.num(warp, "Strength", 40.0);
    b.num(warp, "Scale", 160.0);
    let radius = b.node("Length", 660.0, 0.0);
    b.link(warp, "Position", radius, "Vector");
    let falloff = b.node("Smoothstep", 880.0, 0.0);
    b.num(falloff, "Edge0", 220.0);
    b.num(falloff, "Edge1", 70.0);
    b.link(radius, "Result", falloff, "Value");
    let shape = b.node("Remap", 1100.0, 0.0);
    b.link(falloff, "Result", shape, "Value");
    b.num(shape, "InMin", 0.0);
    b.num(shape, "InMax", 1.0);
    b.num(shape, "OutMin", -16.0);
    b.num(shape, "OutMax", 10.0);
    let detail = b.node("FBM", 880.0, 200.0);
    b.num(detail, "Scale", 70.0);
    b.num(detail, "Octaves", 4.0);
    b.num(detail, "Seed", 8.0);
    let detail_amp = b.node("Multiply", 1100.0, 200.0);
    b.num(detail_amp, "B", 4.0);
    b.link(detail, "Value", detail_amp, "A");
    let base = b.node("Add", 1320.0, 100.0);
    b.link(shape, "Result", base, "A");
    b.link(detail_amp, "Result", base, "B");
    let peak = b.node("Mountain", 1540.0, 100.0);
    b.link(base, "Result", peak, "Height");
    b.vec(peak, "Center", [20.0, 0.0, -10.0]);
    b.num(peak, "Radius", 110.0);
    b.num(peak, "Peak", 46.0);
    b.num(peak, "Sharpness", 1.4);
    b.num(peak, "Roughness", 0.45);
    let beach = b.node("Beach", 1760.0, 100.0);
    b.link(peak, "Height", beach, "Height");
    b.num(beach, "Width", 3.5);
    b.num(beach, "Flatness", 0.75);
    let ground = b.node("Heightfield", 1980.0, 100.0);
    b.link(beach, "Height", ground, "Height");
    let swell = b.node("Wave Layer", 1540.0, 420.0);
    b.num(swell, "Amplitude", 0.9);
    b.num(swell, "Wavelength", 42.0);
    b.num(swell, "Speed", 7.0);
    b.vec(swell, "Direction", [1.0, 0.0, 0.3]);
    b.num(swell, "Choppiness", 0.7);
    b.num(swell, "Detail", 6.0);
    let chop = b.node("Wave Layer", 1540.0, 700.0);
    b.num(chop, "Amplitude", 0.25);
    b.num(chop, "Wavelength", 11.0);
    b.num(chop, "Speed", 4.0);
    b.vec(chop, "Direction", [-0.4, 0.0, 1.0]);
    b.num(chop, "Detail", 4.0);
    b.num(chop, "Phase", 1.3);
    let waves = b.node("Combine Waves", 1760.0, 520.0);
    b.link(swell, "Waves", waves, "A");
    b.link(chop, "Waves", waves, "B");
    let look = b.node("Water Look", 1760.0, 760.0);
    b.vec(look, "ShallowColor", [0.2, 0.75, 0.72]);
    b.vec(look, "DeepColor", [0.02, 0.1, 0.24]);
    b.num(look, "Clarity", 9.0);
    b.num(look, "Whitecaps", 1.4);
    b.num(look, "ShoreFoam", 1.6);
    b.num(look, "Scatter", 1.3);
    let ocean = b.node("Ocean", 1980.0, 520.0);
    b.num(ocean, "Level", 0.0);
    b.vec(ocean, "Color", [0.05, 0.27, 0.35]);
    b.link(waves, "Waves", ocean, "Waves");
    b.link(look, "Look", ocean, "Look");
    let sand = b.material("", [0.86, 0.78, 0.58], 0.95, 2200.0, -260.0);
    let wet = b.material("", [0.6, 0.53, 0.38], 0.8, 2200.0, -120.0);
    let grass = b.material("", [0.28, 0.55, 0.2], 0.95, 2200.0, 20.0);
    let rock = b.material("", [0.48, 0.45, 0.42], 0.88, 2200.0, 160.0);
    let slope = b.node("Slope", 2200.0, 320.0);
    b.link(ground, "Shape", slope, "Shape");
    b.num(slope, "MaxAngle", 36.0);
    let land = b.node("Height Mask", 2200.0, 500.0);
    b.num(land, "Min", 2.8);
    b.num(land, "Max", 1000.0);
    b.num(land, "Falloff", 0.8);
    let seabed = b.node("Height Mask", 2200.0, 680.0);
    b.num(seabed, "Min", -1000.0);
    b.num(seabed, "Max", -1.5);
    b.num(seabed, "Falloff", 0.5);
    let green = b.mask_product((slope, "Mask"), (land, "Mask"), 2440.0, 420.0);
    let rocky = b.layer(sand, rock, (land, "Mask"), 1.0, 2440.0, -200.0);
    let grassy = b.layer(rocky, grass, (green, "Mask"), 2.0, 2680.0, -120.0);
    let damp = b.layer(grassy, wet, (seabed, "Mask"), 1.0, 2920.0, -40.0);
    let tufts = b.node("Noise Mask", 2440.0, 640.0);
    b.num(tufts, "Scale", 22.0);
    b.num(tufts, "Threshold", -0.1);
    let dune = b.node("Height Mask", 2440.0, 820.0);
    b.num(dune, "Min", 1.5);
    b.num(dune, "Max", 4.5);
    b.num(dune, "Falloff", 0.8);
    let dune_grass = b.mask_product((dune, "Mask"), (tufts, "Mask"), 2680.0, 760.0);
    let lawn = b.grass(2920.0, 300.0, &[("Density", 7.0), ("Height", 1.1), ("HeightVariation", 0.45), ("MaxSlope", 38.0)], [[0.18, 0.46, 0.12], [0.55, 0.8, 0.3]], "Blade");
    b.link(green, "Mask", lawn, "Mask");
    let reeds = b.grass(2920.0, 700.0, &[("Density", 3.0), ("Height", 1.8), ("HeightVariation", 0.4), ("Width", 0.06), ("Stiffness", 0.25), ("Seed", 4.0)], [[0.52, 0.52, 0.3], [0.86, 0.8, 0.55]], "Blade");
    b.link(dune_grass, "Mask", reeds, "Mask");
    let foam = b.node("Foam Settings", 2920.0, 1000.0);
    b.num(foam, "Decay", 5.0);
    b.num(foam, "Spread", 3.5);
    let output = b.node("Terrain Output", 3200.0, 100.0);
    b.link(ground, "Shape", output, "Density");
    b.link(damp, "Material", output, "Material");
    b.link(ocean, "Water", output, "Water");
    b.link(lawn, "Grass", output, "Grass1");
    b.link(reeds, "Grass", output, "Grass2");
    b.graph
}

pub fn mountains() -> TerrainGraph {
    let mut b = Builder::new();
    let ridges = b.node("Ridged Multifractal", 0.0, 0.0);
    b.num(ridges, "Scale", 340.0);
    b.num(ridges, "Octaves", 6.0);
    b.num(ridges, "Seed", 21.0);
    let ridge_height = b.node("Multiply", 240.0, 0.0);
    b.num(ridge_height, "B", 110.0);
    b.link(ridges, "Value", ridge_height, "A");
    let rolling = b.node("FBM", 0.0, 220.0);
    b.num(rolling, "Scale", 700.0);
    b.num(rolling, "Octaves", 3.0);
    let rolling_height = b.node("Multiply", 240.0, 220.0);
    b.num(rolling_height, "B", 26.0);
    b.link(rolling, "Value", rolling_height, "A");
    let sum = b.node("Add", 460.0, 100.0);
    b.link(ridge_height, "Result", sum, "A");
    b.link(rolling_height, "Result", sum, "B");
    let lower = b.node("Subtract", 680.0, 100.0);
    b.link(sum, "Result", lower, "A");
    b.num(lower, "B", 30.0);
    let eroded = b.node("Thermal Erosion", 900.0, 100.0);
    b.link(lower, "Result", eroded, "Height");
    b.num(eroded, "Iterations", 14.0);
    b.num(eroded, "Talus", 38.0);
    b.num(eroded, "CellSize", 3.0);
    let look = b.node("Water Look", 900.0, 400.0);
    b.vec(look, "ShallowColor", [0.35, 0.6, 0.6]);
    b.vec(look, "DeepColor", [0.06, 0.2, 0.25]);
    b.num(look, "Clarity", 3.0);
    b.num(look, "Whitecaps", 2.0);
    b.num(look, "Ripples", 2.2);
    let current = b.node("Wave Layer", 900.0, 680.0);
    b.num(current, "Amplitude", 0.15);
    b.num(current, "Wavelength", 6.0);
    b.num(current, "Speed", 6.0);
    b.num(current, "Choppiness", 0.9);
    b.num(current, "Detail", 4.0);
    let path = b.node("FBM", 900.0, -260.0);
    b.num(path, "Scale", 520.0);
    b.num(path, "Octaves", 3.0);
    b.num(path, "Seed", 2.0);
    let valley = b.node("Canyon", 1140.0, -200.0);
    b.link(eroded, "Height", valley, "Height");
    b.link(path, "Value", valley, "Path");
    b.num(valley, "Width", 150.0);
    b.num(valley, "Depth", 0.0);
    b.num(valley, "Steepness", 0.35);
    let floor = b.node("Min", 1140.0, -40.0);
    b.link(eroded, "Height", floor, "A");
    b.num(floor, "B", -18.0);
    let flattened = b.node("Lerp", 1380.0, -120.0);
    b.link(eroded, "Height", flattened, "A");
    b.link(floor, "Result", flattened, "B");
    b.link(valley, "Mask", flattened, "T");
    let river = b.node("River", 1140.0, 100.0);
    b.link(flattened, "Result", river, "Height");
    b.link(path, "Value", river, "Path");
    b.num(river, "Width", 16.0);
    b.num(river, "Depth", 6.0);
    b.num(river, "Bank", 16.0);
    b.num(river, "WaterDepth", 4.0);
    b.num(river, "Smoothing", 16.0);
    b.vec(river, "Color", [0.1, 0.3, 0.32]);
    b.link(look, "Look", river, "Look");
    b.link(current, "Waves", river, "Waves");
    let ground = b.node("Heightfield", 1380.0, 0.0);
    b.link(river, "Height", ground, "Height");
    let tunnels = b.node("Cave Tunnels", 1380.0, 220.0);
    b.num(tunnels, "Scale", 110.0);
    b.num(tunnels, "Radius", 5.0);
    b.num(tunnels, "Seed", 6.0);
    let roof = b.node("Add", 1600.0, 120.0);
    b.link(ground, "Shape", roof, "A");
    b.num(roof, "B", 3.0);
    let deep = b.node("Max", 1600.0, 260.0);
    b.link(tunnels, "Shape", deep, "A");
    b.link(roof, "Result", deep, "B");
    let carved = b.node("Subtract Shape", 1820.0, 100.0);
    b.link(ground, "Shape", carved, "A");
    b.link(deep, "Result", carved, "B");
    b.num(carved, "Smoothness", 2.0);
    let rock = b.material("", [0.42, 0.4, 0.38], 0.9, 1820.0, -320.0);
    let grass = b.material("Alpine", [0.32, 0.47, 0.2], 0.95, 1820.0, -460.0);
    let snow = b.material("", [0.93, 0.95, 0.98], 0.6, 1820.0, -600.0);
    let gravel = b.material("", [0.5, 0.46, 0.4], 1.0, 1820.0, -740.0);
    let meadows = b.node("Layer Rules", 2060.0, -420.0);
    b.link(rock, "Material", meadows, "Base");
    b.link(grass, "Material", meadows, "Layer");
    b.link(ground, "Shape", meadows, "Shape");
    b.num(meadows, "MaxHeight", 40.0);
    b.num(meadows, "MaxSlope", 34.0);
    b.num(meadows, "Depth", 3.0);
    b.num(meadows, "Blend", 5.0);
    let caps = b.node("Layer Rules", 2300.0, -520.0);
    b.link(meadows, "Material", caps, "Base");
    b.link(snow, "Material", caps, "Layer");
    b.link(ground, "Shape", caps, "Shape");
    b.num(caps, "MinHeight", 58.0);
    b.num(caps, "MaxSlope", 52.0);
    b.num(caps, "Depth", 4.0);
    b.num(caps, "Blend", 8.0);
    let bed = b.layer(caps, gravel, (river, "Mask"), 2.0, 2540.0, -420.0);
    let alpine_mask = b.node("Material Mask", 2540.0, -180.0);
    b.link(bed, "Material", alpine_mask, "Material");
    b.link(grass, "Material", alpine_mask, "Match");
    let shade = b.node("Noise Mask", 2540.0, 0.0);
    b.num(shade, "Scale", 60.0);
    b.num(shade, "Threshold", 0.0);
    b.num(shade, "Falloff", 1.2);
    let tint_a = b.node("Constant Color", 2540.0, 180.0);
    b.vec(tint_a, "Color", [1.0, 1.0, 1.0]);
    let tint_b = b.node("Constant Color", 2540.0, 300.0);
    b.vec(tint_b, "Color", [1.25, 1.05, 0.7]);
    let tint = b.node("Lerp", 2780.0, 200.0);
    b.link(tint_a, "Color", tint, "A");
    b.link(tint_b, "Color", tint, "B");
    b.link(shade, "Mask", tint, "T");
    let alpine = b.grass(2780.0, -200.0, &[("Density", 6.0), ("Height", 0.8), ("HeightVariation", 0.5), ("MaxSlope", 40.0), ("LodDistance", 50.0), ("DrawDistance", 160.0)], [[0.24, 0.4, 0.14], [0.6, 0.7, 0.32]], "Blade");
    b.link(alpine_mask, "Mask", alpine, "Mask");
    b.link(tint, "Result", alpine, "Tint");
    let output = b.node("Terrain Output", 3060.0, 0.0);
    b.link(carved, "Shape", output, "Density");
    b.link(bed, "Material", output, "Material");
    b.link(river, "Water", output, "Water");
    b.link(alpine, "Grass", output, "Grass1");
    b.graph
}

