use crate::shade_enum;

shade_enum! {
    pub enum ReflectionProbeMode: REFLECTION_PROBE_MODE {
        Baked = 0,
        Realtime = 1,
    }
}

impl Default for ReflectionProbeMode {
    fn default() -> Self {
        Self::Baked
    }
}

shade_enum! {
    pub enum LensFlareStyle: LENS_FLARE_STYLE {
        Glow = 0,
        Ghosts = 1,
        Anamorphic = 2,
    }
}

impl Default for LensFlareStyle {
    fn default() -> Self {
        Self::Ghosts
    }
}

shade_enum! {
    pub enum LightTextureLayout: LIGHT_TEXTURE_LAYOUT {
        CrossVertical = 0,
        CrossHorizontal = 1,
        SequenceVertical = 2,
        SequenceHorizontal = 3,
    }
}

impl Default for LightTextureLayout {
    fn default() -> Self {
        Self::CrossVertical
    }
}

shade_enum! {
    pub enum DepthOfFieldMode: DEPTH_OF_FIELD_MODE {
        Gaussian = 0,
        Bokeh = 1,
    }
}

impl Default for DepthOfFieldMode {
    fn default() -> Self {
        Self::Gaussian
    }
}

shade_enum! {
    pub enum Tonemapper: TONEMAPPER {
        Automatic = 0,
        None = 1,
        Reinhard = 2,
        ReinhardLuminance = 3,
        AcesFitted = 4,
        AgX = 5,
        SomewhatBoringDisplayTransform = 6,
        TonyMcMapface = 7,
        BlenderFilmic = 8,
        KhronosPbrNeutral = 9,
    }
}

impl Default for Tonemapper {
    fn default() -> Self {
        Self::Automatic
    }
}

shade_enum! {
    pub enum ReflectionQuality: REFLECTION_QUALITY {
        Low = 0,
        Medium = 1,
        High = 2,
    }
}

impl Default for ReflectionQuality {
    fn default() -> Self {
        Self::Medium
    }
}

pub static LIGHTING_ENUMS: [&super::EnumDescriptor; 6] =
    [&REFLECTION_PROBE_MODE, &LENS_FLARE_STYLE, &LIGHT_TEXTURE_LAYOUT, &DEPTH_OF_FIELD_MODE, &TONEMAPPER, &REFLECTION_QUALITY];
