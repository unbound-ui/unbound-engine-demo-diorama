//! Pure-CPU contracts shared across simulation, 3D rendering, audio, and UI layers.
//!
//! All types in this module are strictly deterministic and contain zero
//! non-deterministic containers or wall-clock dependencies.

pub use unbound_engine::core::{CameraTarget, Vec2, Vec3};

/// Authoritative game phase for the diorama puzzle loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GamePhase {
    /// Title overlay shown over the live courtyard preview.
    #[default]
    Title,
    /// Active 3D puzzle gameplay.
    Playing,
    /// Simulation frozen while the pause menu is open.
    Paused,
    /// Player crossed the unlocked stone gate into the sanctuary.
    Victory,
}

/// Per-frame player input sampled from keyboard/controller state.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DioramaInput {
    /// Normalized XZ movement input (`x`: right/left, `y`: down/up where `-1` moves north `-Z`).
    pub move_axis: Vec2,
    /// One-shot jump edge (`Space`).
    pub jump_pressed: bool,
    /// One-shot confirm edge (`Enter`).
    pub confirm_pressed: bool,
    /// One-shot level reset edge (`R`).
    pub reset_pressed: bool,
    /// One-shot pause toggle edge (`Esc`).
    pub pause_pressed: bool,
}

/// Discrete UI commands emitted by overlay buttons or hotkeys.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiAction {
    /// Enter active gameplay from the title screen.
    StartGame,
    /// Pause active simulation.
    PauseGame,
    /// Resume paused simulation.
    ResumeGame,
    /// Reset the courtyard puzzle and start fresh.
    ResetLevel,
    /// Return to the title screen.
    ReturnToTitle,
    /// Toggle global audio mute.
    ToggleMute,
    /// Adjust master volume in `[0.0, 1.0]`.
    SetMasterVolume(f32),
    /// Request application exit.
    QuitApp,
}

/// Semantic gameplay/UI audio events routed to the procedural synthesizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioEvent {
    /// Hero jumped off the ground or platform.
    Jump,
    /// Hero landed back on a solid surface.
    Land,
    /// Wooden crate was pushed across the stone floor.
    CratePush,
    /// Courtyard pressure plate was pressed down.
    PlateActivated,
    /// Courtyard pressure plate was released.
    PlateReleased,
    /// Ancient stone gate opened.
    GateOpened,
    /// Bonus starlight relic collected.
    RelicCollected,
    /// Sanctuary goal reached.
    Victory,
    /// UI button click or menu confirmation.
    UiConfirm,
}

/// Read-only HUD snapshot emitted by the simulation each frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HudSnapshot {
    /// Current game phase.
    pub phase: GamePhase,
    /// Elapsed gameplay time in seconds (frozen when paused/title/victory).
    pub elapsed_secs: f32,
    /// Total fixed simulation ticks executed in the current run.
    pub sim_ticks: u64,
    /// Current hero world position.
    pub hero_pos: Vec3,
    /// Whether the hero is grounded on floor, stairs, or moving platform.
    pub hero_grounded: bool,
    /// Whether the pressure plate is currently held down.
    pub plate_activated: bool,
    /// Whether the stone gate is currently open (`gate_open_ratio >= 0.85`).
    pub gate_opened: bool,
    /// Gate opening progress in `[0.0, 1.0]`.
    pub gate_open_ratio: f32,
    /// Number of collected bonus relics.
    pub relics_collected: u32,
    /// Total bonus relics placed in the courtyard.
    pub total_relics: u32,
    /// Whether the spring-arm camera is currently pulled inward by geometry.
    pub camera_occluded: bool,
    /// Cumulative platform carry ticks observed during the run.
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

/// Static box collider visual descriptor in the diorama courtyard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticBlockSnapshot {
    /// World center.
    pub center: Vec3,
    /// Half extents `(hx, hy, hz)`.
    pub half_extents: Vec3,
}

/// Read-only 3D render snapshot synchronized to the procedural PBR scene batcher.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSceneSnapshot {
    /// Current game phase.
    pub phase: GamePhase,
    /// Monotonic simulation time in seconds for subtle animations.
    pub sim_time_secs: f32,
    /// Hero KCC capsule center position.
    pub hero_pos: Vec3,
    /// Hero facing yaw in radians.
    pub hero_yaw: f32,
    /// Hero lantern socket world position.
    pub lantern_pos: Vec3,
    /// Whether the hero is currently grounded.
    pub hero_grounded: bool,
    /// Dynamic 20kg wooden push-crate center position.
    pub crate_pos: Vec3,
    /// Pressure plate center position.
    pub plate_pos: Vec3,
    /// Pressure plate activation radius.
    pub plate_radius: f32,
    /// Whether the pressure plate is pressed.
    pub plate_activated: bool,
    /// Stone gate center position (moves upward as gate opens).
    pub gate_pos: Vec3,
    /// Stone gate half extents.
    pub gate_half_extents: Vec3,
    /// Gate open progress in `[0.0, 1.0]`.
    pub gate_open_ratio: f32,
    /// Reciprocating moving platform center position.
    pub moving_platform_pos: Vec3,
    /// Moving platform half extents.
    pub moving_platform_half_extents: Vec3,
    /// Bonus relic world position and collected flag.
    pub relic_pos: Vec3,
    /// Whether the bonus relic has been collected.
    pub relic_collected: bool,
    /// Sanctuary goal world position and trigger radius.
    pub goal_pos: Vec3,
    /// Sanctuary goal trigger radius.
    pub goal_radius: f32,
    /// NavMesh patrol guardian position and facing yaw.
    pub guard_pos: Vec3,
    /// Patrol guardian facing yaw in radians.
    pub guard_yaw: f32,
    /// 6-step eastern staircase blocks.
    pub stair_steps: Vec<StaticBlockSnapshot>,
    /// Eastern upper terrace block.
    pub terrace_block: StaticBlockSnapshot,
    /// Central courtyard pillar block.
    pub pillar_block: StaticBlockSnapshot,
    /// Resolved follow camera target (already spring-arm anti-clipped).
    pub camera_target: CameraTarget,
}

/// Aggregated output returned from each simulation tick.
#[derive(Debug, Clone)]
pub struct SimulationStepOutput {
    /// Number of fixed 60 Hz steps executed during this frame.
    pub steps_executed: u32,
    /// Latest read-only HUD snapshot.
    pub hud: HudSnapshot,
    /// Latest read-only 3D render snapshot.
    pub scene: RenderSceneSnapshot,
    /// Audio events emitted during this frame.
    pub audio_events: Vec<AudioEvent>,
}
