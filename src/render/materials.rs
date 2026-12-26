use unbound_3d_core::{EnvironmentSource, LightingConfig, PbrMaterial};

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialSlot {
    CourtyardFloor = 0,
    StoneArchitecture = 1,
    WoodenCrate = 2,
    OpaqueCharacter = 3,
    MetallicAccent = 4,
    ActiveGlow = 5,
    LockedGlow = 6,
    RelicGoldGlow = 7,
}

impl MaterialSlot {
    pub const COUNT: usize = 8;

    pub const ALL: [Self; Self::COUNT] = [
        Self::CourtyardFloor,
        Self::StoneArchitecture,
        Self::WoodenCrate,
        Self::OpaqueCharacter,
        Self::MetallicAccent,
        Self::ActiveGlow,
        Self::LockedGlow,
        Self::RelicGoldGlow,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MaterialPalette;

impl MaterialPalette {
    #[must_use]
    pub fn build_materials() -> Vec<PbrMaterial> {
        vec![
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.88)
                .with_metallic(0.04),
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.76)
                .with_metallic(0.06),
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.54)
                .with_metallic(0.14),
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.42)
                .with_metallic(0.18),
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.28)
                .with_metallic(0.78)
                .with_emissive([0.10, 0.44, 0.68], 0.45),
            PbrMaterial::default()
                .with_base_color([0.88, 1.0, 0.94, 1.0])
                .with_roughness(0.20)
                .with_metallic(0.10)
                .with_emissive([0.18, 0.94, 0.56], 2.2),
            PbrMaterial::default()
                .with_base_color([1.0, 0.84, 0.78, 1.0])
                .with_roughness(0.24)
                .with_metallic(0.10)
                .with_emissive([0.98, 0.28, 0.16], 1.9),
            PbrMaterial::default()
                .with_base_color([1.0, 0.96, 0.82, 1.0])
                .with_roughness(0.18)
                .with_metallic(0.32)
                .with_emissive([1.0, 0.78, 0.24], 2.4),
        ]
    }
}

#[must_use]
pub fn diorama_lighting_config() -> LightingConfig {
    LightingConfig {
        key_light_direction: [0.52, 0.82, 0.44],
        key_light_color: [1.0, 0.95, 0.86],
        key_light_intensity: 2.9,
        environment: EnvironmentSource::ProceduralStudio {
            intensity: 0.90,
            rotation_rad: 0.35,
        },
        exposure: 1.08,
    }
}

#[must_use]
pub fn linear_channel_to_srgb(channel: f32) -> f32 {
    if !channel.is_finite() {
        return 0.0;
    }
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[must_use]
pub fn linear_to_srgb(linear: [f32; 3]) -> [f32; 3] {
    [
        linear_channel_to_srgb(linear[0]),
        linear_channel_to_srgb(linear[1]),
        linear_channel_to_srgb(linear[2]),
    ]
}
