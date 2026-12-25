//! Procedural 3D PBR scene batching, high-contrast material palette, and camera rig.

pub mod batcher;
pub mod materials;

pub use batcher::{BatchScratchBuffers, BatchStats, DioramaSceneBatcher};
pub use materials::{MaterialPalette, MaterialSlot, diorama_lighting_config, linear_to_srgb};
pub use unbound_engine::render::{
    FollowCameraConfig, FollowCameraRig, ViewportBridge, ViewportBridgeConfig,
};
