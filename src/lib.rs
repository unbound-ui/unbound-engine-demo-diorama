pub mod app;
pub mod audio;
pub mod contracts;
pub mod control_plane;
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
pub use control_plane::{
    DioramaControlPlaneConfig, DioramaControlPlaneHost, DioramaDebugCapabilityProvider,
    DioramaLaunchOptions, FLAG_DEV_CTL, FLAG_ENABLE_DEBUG_CAPABILITIES, parse_launch_args,
    send_local_ipc_http_request,
};
pub use sim::{DioramaConfig, DioramaSimulation};
