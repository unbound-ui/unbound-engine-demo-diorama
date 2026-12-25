//! `diorama-demo`: Playable 3D Diorama puzzle & platformer showcase powered by Unbound Engine.

pub mod app;
pub mod audio;
pub mod contracts;
pub mod render;
pub mod sim;
pub mod ui;

pub use app::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, DioramaApp, DioramaAppState, NODE_OVERLAY_ROOT,
    NODE_ROOT, NODE_VIEWPORT,
};
pub use contracts::{
    AudioEvent, CameraTarget, DioramaInput, GamePhase, HudSnapshot, RenderSceneSnapshot,
    SimulationStepOutput, StaticBlockSnapshot, UiAction,
};
pub use sim::{DioramaConfig, DioramaSimulation};
