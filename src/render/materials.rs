//! High-contrast semantic PBR material slots and warm/cool courtyard lighting.

use unbound_3d_core::{EnvironmentSource, LightingConfig, PbrMaterial};

/// Semantic material slots used by the diorama courtyard batcher.
#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialSlot {
    /// Matte slate-blue courtyard flagstones.
    CourtyardFloor = 0,
    /// Carved limestone walls, pillar, stairs, and terrace blocks.
    StoneArchitecture = 1,
    /// Warm oak wooden push-crate with iron corner straps.
    WoodenCrate = 2,
    /// Hero character, patrol guardian body, and opaque props.
    OpaqueCharacter = 3,
    /// Metallic moving platform frame and guardian armor trim.
    MetallicAccent = 4,
    /// Active emerald-cyan glow (pressed plate, open gate, sanctuary beacon).
    ActiveGlow = 5,
    /// Locked amber-crimson emissive indicator (locked gate, idle plate rim).
    LockedGlow = 6,
    /// Warm golden lantern & bonus starlight relic crystal.
    RelicGoldGlow = 7,
}

impl MaterialSlot {
    /// Total number of material slots.
    pub const COUNT: usize = 8;

    /// All material slots in index order.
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

    /// Index into `MeshData::materials`.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Builder for the 8 high-contrast diorama PBR materials.
#[derive(Debug, Default, Clone, Copy)]
pub struct MaterialPalette;

impl MaterialPalette {
    /// Construct the PBR material table matching [`MaterialSlot::ALL`].
    #[must_use]
    pub fn build_materials() -> Vec<PbrMaterial> {
        vec![
            // CourtyardFloor: cool slate flagstones so foreground props pop clearly.
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.88)
                .with_metallic(0.04),
            // StoneArchitecture: carved sandstone/limestone blocks.
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.76)
                .with_metallic(0.06),
            // WoodenCrate: rich warm timber with moderate satin sheen.
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.54)
                .with_metallic(0.14),
            // OpaqueCharacter: hero & guardian surfaces tinted via sRGB vertex colors.
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.42)
                .with_metallic(0.18),
            // MetallicAccent: brushed bronze/teal platform trim and guardian pauldrons.
            PbrMaterial::default()
                .with_base_color([1.0, 1.0, 1.0, 1.0])
                .with_roughness(0.28)
                .with_metallic(0.78)
                .with_emissive([0.10, 0.44, 0.68], 0.45),
            // ActiveGlow: vivid emerald-cyan emissive for unlocked puzzle state.
            PbrMaterial::default()
                .with_base_color([0.88, 1.0, 0.94, 1.0])
                .with_roughness(0.20)
                .with_metallic(0.10)
                .with_emissive([0.18, 0.94, 0.56], 2.2),
            // LockedGlow: warm crimson-orange emissive for locked gate / idle plate.
            PbrMaterial::default()
                .with_base_color([1.0, 0.84, 0.78, 1.0])
                .with_roughness(0.24)
                .with_metallic(0.10)
                .with_emissive([0.98, 0.28, 0.16], 1.9),
            // RelicGoldGlow: warm amber-gold lantern & starlight relic / goal crystal.
            PbrMaterial::default()
                .with_base_color([1.0, 0.96, 0.82, 1.0])
                .with_roughness(0.18)
                .with_metallic(0.32)
                .with_emissive([1.0, 0.78, 0.24], 2.4),
        ]
    }
}

/// High-contrast warm key + cool studio environment lighting for the courtyard.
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

/// Convert a single linear RGB channel to sRGB (IEC 61966-2-1).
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

/// Convert linear RGB to sRGB vertex color for `pbr.frag.slang`.
#[must_use]
pub fn linear_to_srgb(linear: [f32; 3]) -> [f32; 3] {
    [
        linear_channel_to_srgb(linear[0]),
        linear_channel_to_srgb(linear[1]),
        linear_channel_to_srgb(linear[2]),
    ]
}
