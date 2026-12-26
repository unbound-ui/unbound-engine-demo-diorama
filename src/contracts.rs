pub use unbound_engine::core::{CameraTarget, Vec2, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GamePhase {
    #[default]
    Title,
    Playing,
    Paused,
    Victory,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DioramaInput {
    pub move_axis: Vec2,
    pub jump_pressed: bool,
    pub confirm_pressed: bool,
    pub reset_pressed: bool,
    pub pause_pressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiAction {
    StartGame,
    PauseGame,
    ResumeGame,
    ResetLevel,
    ReturnToTitle,
    ToggleMute,
    SetMasterVolume(f32),
    QuitApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioEvent {
    Jump,
    Land,
    CratePush,
    PlateActivated,
    PlateReleased,
    GateOpened,
    RelicCollected,
    Victory,
    UiConfirm,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HudSnapshot {
    pub phase: GamePhase,
    pub elapsed_secs: f32,
    pub sim_ticks: u64,
    pub hero_pos: Vec3,
    pub hero_grounded: bool,
    pub plate_activated: bool,
    pub gate_opened: bool,
    pub gate_open_ratio: f32,
    pub relics_collected: u32,
    pub total_relics: u32,
    pub camera_occluded: bool,
    pub platform_carry_ticks: u32,
}

impl Default for HudSnapshot {
    fn default() -> Self {
        Self {
            phase: GamePhase::Title,
            elapsed_secs: 0.0,
            sim_ticks: 0,
            hero_pos: Vec3::new(0.0, 1.0, 6.5),
            hero_grounded: true,
            plate_activated: false,
            gate_opened: false,
            gate_open_ratio: 0.0,
            relics_collected: 0,
            total_relics: 1,
            camera_occluded: false,
            platform_carry_ticks: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticBlockSnapshot {
    pub center: Vec3,
    pub half_extents: Vec3,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderSceneSnapshot {
    pub phase: GamePhase,
    pub sim_time_secs: f32,
    pub hero_pos: Vec3,
    pub hero_yaw: f32,
    pub lantern_pos: Vec3,
    pub hero_grounded: bool,
    pub crate_pos: Vec3,
    pub plate_pos: Vec3,
    pub plate_radius: f32,
    pub plate_activated: bool,
    pub gate_pos: Vec3,
    pub gate_half_extents: Vec3,
    pub gate_open_ratio: f32,
    pub moving_platform_pos: Vec3,
    pub moving_platform_half_extents: Vec3,
    pub relic_pos: Vec3,
    pub relic_collected: bool,
    pub goal_pos: Vec3,
    pub goal_radius: f32,
    pub guard_pos: Vec3,
    pub guard_yaw: f32,
    pub stair_steps: Vec<StaticBlockSnapshot>,
    pub terrace_block: StaticBlockSnapshot,
    pub pillar_block: StaticBlockSnapshot,
    pub camera_target: CameraTarget,
}

#[derive(Debug, Clone)]
pub struct SimulationStepOutput {
    pub steps_executed: u32,
    pub hud: HudSnapshot,
    pub scene: RenderSceneSnapshot,
    pub audio_events: Vec<AudioEvent>,
}
