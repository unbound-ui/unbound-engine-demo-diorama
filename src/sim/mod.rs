//! Pure-CPU deterministic 3D Diorama puzzle simulation core.
//!
//! Strictly obeys the determinism guardrail:
//! - Zero `HashMap` / `HashSet`
//! - Zero `Instant::now` / `SystemTime`
//! - Fixed 60 Hz physics & NavMesh stepping via `unbound_engine` subsystems.

use unbound_engine::core::{
    Blake3Hasher, CameraTarget, DirtyDomain, EngineApp, Entity, FixedTimestepClock,
    PreviousTransform, Transform, Vec2, Vec3,
};
use unbound_engine::nav::{
    AgentState, NavAgentConfig, NavMeshAsset, NavMeshBakeConfig, NavMeshInputGeometry, NavRuntime,
    bake_navmesh,
};
use unbound_engine::physics::{Collider, KccConfig, KccInput, KccState, PhysicsWorld, RigidBody};
use unbound_engine::render::{SpringArmConfig, SpringArmState};
use unbound_engine::{
    assemble_headless_app, compute_layered_world_hash, resolve_spring_arm_with_physics,
};

use crate::contracts::{
    AudioEvent, DioramaInput, GamePhase, HudSnapshot, RenderSceneSnapshot, SimulationStepOutput,
    StaticBlockSnapshot, UiAction,
};

#[cfg(test)]
mod tests;

/// Fixed simulation timestep (60 Hz).
pub const FIXED_DT: f32 = 1.0 / 60.0;
/// Deterministic world seed for the courtyard diorama.
pub const DIORAMA_SEED: u64 = 0xD10A_2026_0012;

/// Hero initial spawn position in the southern courtyard.
pub const HERO_SPAWN: Vec3 = Vec3::new(0.0, 1.0, 6.5);
/// Dynamic 20kg push-crate initial position.
pub const CRATE_SPAWN: Vec3 = Vec3::new(-3.2, 0.5, 3.2);
/// Pressure plate world position.
pub const PLATE_POS: Vec3 = Vec3::new(-3.2, 0.03, -1.2);
/// Pressure plate activation radius in meters.
pub const PLATE_RADIUS: f32 = 1.25;
/// Stone gate closed center position.
pub const GATE_CLOSED_POS: Vec3 = Vec3::new(0.0, 1.6, -4.5);
/// Stone gate half extents `(hx, hy, hz)`.
pub const GATE_HALF_EXTENTS: Vec3 = Vec3::new(2.0, 1.6, 0.35);
/// Stone gate vertical lift distance when fully opened.
pub const GATE_LIFT_HEIGHT: f32 = 3.1;
/// Sanctuary goal world position (north of the stone gate).
pub const GOAL_POS: Vec3 = Vec3::new(0.0, 0.05, -8.5);
/// Sanctuary goal trigger radius in meters.
pub const GOAL_RADIUS: f32 = 1.8;
/// Bonus starlight relic world position on the eastern terrace.
pub const RELIC_POS: Vec3 = Vec3::new(7.8, 2.15, 3.5);
/// Bonus relic pickup radius in meters.
pub const RELIC_PICKUP_RADIUS: f32 = 1.35;
/// Moving platform half extents.
pub const PLATFORM_HALF_EXTENTS: Vec3 = Vec3::new(1.5, 0.18, 1.5);
/// Moving platform fixed Y center (top surface sits at `Y = 1.50m`).
pub const PLATFORM_Y: f32 = 1.32;
/// Moving platform fixed Z coordinate.
pub const PLATFORM_Z: f32 = -0.8;
/// Moving platform reciprocating X bounds.
pub const PLATFORM_MIN_X: f32 = 3.5;
pub const PLATFORM_MAX_X: f32 = 7.5;
/// Central courtyard pillar block.
pub const PILLAR_BLOCK: StaticBlockSnapshot = StaticBlockSnapshot {
    center: Vec3::new(0.0, 1.5, 1.5),
    half_extents: Vec3::new(0.85, 1.5, 0.85),
};
/// Eastern upper terrace block (`Y = 1.50m` top surface).
pub const TERRACE_BLOCK: StaticBlockSnapshot = StaticBlockSnapshot {
    center: Vec3::new(7.6, 0.75, 3.5),
    half_extents: Vec3::new(2.0, 0.75, 2.0),
};

const HERO_MOVE_SPEED: f32 = 5.4;
const HERO_JUMP_VELOCITY: f32 = 6.4;
const GRAVITY: f32 = 18.0;
const GATE_OPEN_SPEED: f32 = 1.35;
const GATE_CLOSE_SPEED: f32 = 0.85;
const GUARD_WAYPOINTS: [Vec3; 4] = [
    Vec3::new(2.5, 0.0, 1.5),
    Vec3::new(0.0, 0.0, -1.0),
    Vec3::new(-2.0, 0.0, 1.5),
    Vec3::new(0.0, 0.0, 4.0),
];

/// Configuration for the 3D diorama puzzle simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DioramaConfig {
    /// Deterministic RNG / subsystem seed.
    pub seed: u64,
    /// Maximum fixed ticks executed per rendered frame to avoid spiral-of-death.
    pub max_steps_per_frame: u32,
}

impl Default for DioramaConfig {
    fn default() -> Self {
        Self {
            seed: DIORAMA_SEED,
            max_steps_per_frame: 4,
        }
    }
}

/// Pure-CPU deterministic 3D Diorama puzzle simulation.
pub struct DioramaSimulation {
    config: DioramaConfig,
    phase: GamePhase,
    clock: FixedTimestepClock,
    app: EngineApp,
    hero: Entity,
    push_crate: Entity,
    stone_gate: Entity,
    moving_platform: Entity,
    nav_guard: u64,
    guard_waypoint_idx: usize,
    guard_pos: Vec3,
    guard_yaw: f32,
    stair_steps: Vec<StaticBlockSnapshot>,
    spring_arm: SpringArmState,
    camera_target: CameraTarget,
    camera_occluded: bool,
    hero_yaw: f32,
    vertical_vel: f32,
    was_grounded: bool,
    sim_ticks: u64,
    elapsed_secs: f32,
    plate_activated: bool,
    gate_open_ratio: f32,
    gate_opened_announced: bool,
    relic_collected: bool,
    platform_carry_ticks: u32,
    crate_push_cooldown_ticks: u32,
    pending_audio: Vec<AudioEvent>,
}

impl std::fmt::Debug for DioramaSimulation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DioramaSimulation")
            .field("phase", &self.phase)
            .field("sim_ticks", &self.sim_ticks)
            .field("plate_activated", &self.plate_activated)
            .field("gate_open_ratio", &self.gate_open_ratio)
            .field("relic_collected", &self.relic_collected)
            .finish()
    }
}

impl Default for DioramaSimulation {
    fn default() -> Self {
        Self::new(DioramaConfig::default())
    }
}

impl DioramaSimulation {
    /// Construct a fresh diorama simulation starting on the title screen.
    #[must_use]
    pub fn new(config: DioramaConfig) -> Self {
        Self::build_internal(config, GamePhase::Title, HERO_SPAWN)
    }

    /// Construct a diorama simulation immediately in `GamePhase::Playing` (for tests).
    #[must_use]
    pub fn new_playing(config: DioramaConfig) -> Self {
        Self::build_internal(config, GamePhase::Playing, HERO_SPAWN)
    }

    /// Construct a playing simulation with a custom hero spawn position for focused zone tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new_playing_at(config: DioramaConfig, hero_spawn: Vec3) -> Self {
        Self::build_internal(config, GamePhase::Playing, hero_spawn)
    }

    fn build_internal(config: DioramaConfig, initial_phase: GamePhase, hero_spawn: Vec3) -> Self {
        let mut app = assemble_headless_app(config.seed);

        // 1. Offline-bake courtyard NavMesh (ground + central pillar) and spawn patrol guardian.
        let navmesh = build_courtyard_navmesh();
        let nav_guard = {
            let nav = app
                .resources_mut()
                .get_mut::<NavRuntime>()
                .expect("NavRuntime registered in headless app");
            nav.add_island(&navmesh, Vec3::ZERO, 0.0)
                .expect("mount diorama nav island");
            nav.step(FIXED_DT);
            let agent = nav.add_agent(
                GUARD_WAYPOINTS[0],
                NavAgentConfig {
                    radius: 0.4,
                    desired_speed: 2.2,
                    max_speed: 3.0,
                    target_reached_distance: Some(0.45),
                },
            );
            let _ = nav.set_agent_target(agent, Some(GUARD_WAYPOINTS[1]));
            agent
        };

        // 2. Courtyard floor & perimeter walls.
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, -0.5, 0.0)),
            RigidBody::fixed(),
            Collider::cuboid(14.0, 0.5, 14.0),
        ));
        // South rear wall (triggers camera spring-arm pull-in when hero backs up).
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, 2.2, 10.5)),
            RigidBody::fixed(),
            Collider::cuboid(13.0, 2.2, 0.4),
        ));
        // North sanctuary rear wall.
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, 2.2, -12.0)),
            RigidBody::fixed(),
            Collider::cuboid(13.0, 2.2, 0.4),
        ));
        // West & East perimeter walls.
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(-12.0, 2.2, -0.75)),
            RigidBody::fixed(),
            Collider::cuboid(0.4, 2.2, 11.6),
        ));
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(12.0, 2.2, -0.75)),
            RigidBody::fixed(),
            Collider::cuboid(0.4, 2.2, 11.6),
        ));

        // 3. Courtyard partition walls flanking the central stone gate at Z = -4.5.
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(-7.0, 1.8, -4.5)),
            RigidBody::fixed(),
            Collider::cuboid(5.0, 1.8, 0.45),
        ));
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(7.0, 1.8, -4.5)),
            RigidBody::fixed(),
            Collider::cuboid(5.0, 1.8, 0.45),
        ));

        // 4. Central courtyard pillar (NavMesh obstacle & camera occluder).
        app.world_mut().spawn((
            Transform::from_translation(PILLAR_BLOCK.center),
            RigidBody::fixed(),
            Collider::cuboid(
                PILLAR_BLOCK.half_extents.x,
                PILLAR_BLOCK.half_extents.y,
                PILLAR_BLOCK.half_extents.z,
            ),
        ));

        // 5. 6-step eastern staircase (0.25m rise x 0.40m tread, AC-KCC-02 geometry) + terrace.
        let mut stair_steps = Vec::with_capacity(6);
        for i in 0..6 {
            let step_top = (i as f32 + 1.0) * 0.25;
            let center_x = 3.2 + (i as f32) * 0.40 + 0.20;
            let block = StaticBlockSnapshot {
                center: Vec3::new(center_x, step_top * 0.5, 3.5),
                half_extents: Vec3::new(0.20, step_top * 0.5, 1.8),
            };
            app.world_mut().spawn((
                Transform::from_translation(block.center),
                RigidBody::fixed(),
                Collider::cuboid(
                    block.half_extents.x,
                    block.half_extents.y,
                    block.half_extents.z,
                ),
            ));
            stair_steps.push(block);
        }
        app.world_mut().spawn((
            Transform::from_translation(TERRACE_BLOCK.center),
            RigidBody::fixed(),
            Collider::cuboid(
                TERRACE_BLOCK.half_extents.x,
                TERRACE_BLOCK.half_extents.y,
                TERRACE_BLOCK.half_extents.z,
            ),
        ));

        // 6. Kinematic stone gate (rises smoothly when the pressure plate is pressed).
        let stone_gate = app.world_mut().spawn((
            Transform::from_translation(GATE_CLOSED_POS),
            PreviousTransform(Transform::from_translation(GATE_CLOSED_POS)),
            RigidBody::kinematic_position(),
            Collider::cuboid(
                GATE_HALF_EXTENTS.x,
                GATE_HALF_EXTENTS.y,
                GATE_HALF_EXTENTS.z,
            ),
        ));

        // 7. Reciprocating moving platform (kinematic body carrying the hero KCC).
        let plat_start = Vec3::new(deterministic_platform_x(0), PLATFORM_Y, PLATFORM_Z);
        let moving_platform = app.world_mut().spawn((
            Transform::from_translation(plat_start),
            PreviousTransform(Transform::from_translation(plat_start)),
            RigidBody::kinematic_position(),
            Collider::cuboid(
                PLATFORM_HALF_EXTENTS.x,
                PLATFORM_HALF_EXTENTS.y,
                PLATFORM_HALF_EXTENTS.z,
            ),
        ));

        // 8. 20kg dynamic wooden push-crate (AC-KCC-04).
        let push_crate = app.world_mut().spawn((
            Transform::from_translation(CRATE_SPAWN),
            PreviousTransform(Transform::from_translation(CRATE_SPAWN)),
            RigidBody::dynamic().with_additional_mass(20.0),
            Collider::cuboid(0.45, 0.45, 0.45).with_friction(0.16),
        ));

        // 9. Hero KCC capsule (half_height 0.5 + radius 0.35 = 0.85m).
        let hero = app.world_mut().spawn((
            Transform::from_translation(hero_spawn),
            PreviousTransform(Transform::from_translation(hero_spawn)),
            RigidBody::kinematic_position(),
            Collider::capsule_y(0.5, 0.35),
            KccConfig::default(),
            KccInput::default(),
            KccState::default(),
        ));

        // Settle initial broadphase with 1 zero-input tick so queries are immediately populated.
        app.step_fixed_ticks(1);

        let mut spring_arm = SpringArmState::new(SpringArmConfig {
            desired_arm_len: 10.5,
            min_arm_len: 1.6,
            return_speed: 6.0,
            probe_radius: SpringArmConfig::probe_radius_for_near(0.1),
        });
        let (camera_target, camera_occluded) =
            compute_follow_camera(&mut spring_arm, &app, hero, hero_spawn);

        Self {
            config,
            phase: initial_phase,
            clock: FixedTimestepClock::new(
                FIXED_DT,
                (config.max_steps_per_frame.max(1) as f32) * FIXED_DT,
            ),
            app,
            hero,
            push_crate,
            stone_gate,
            moving_platform,
            nav_guard,
            guard_waypoint_idx: 1,
            guard_pos: GUARD_WAYPOINTS[0],
            guard_yaw: 0.0,
            stair_steps,
            spring_arm,
            camera_target,
            camera_occluded,
            hero_yaw: std::f32::consts::PI,
            vertical_vel: 0.0,
            was_grounded: true,
            sim_ticks: 0,
            elapsed_secs: 0.0,
            plate_activated: false,
            gate_open_ratio: 0.0,
            gate_opened_announced: false,
            relic_collected: false,
            platform_carry_ticks: 0,
            crate_push_cooldown_ticks: 0,
            pending_audio: Vec::new(),
        }
    }

    /// Return the current authoritative game phase.
    #[must_use]
    pub const fn phase(&self) -> GamePhase {
        self.phase
    }

    /// Return total fixed ticks executed in the current run.
    #[must_use]
    pub const fn sim_ticks(&self) -> u64 {
        self.sim_ticks
    }

    /// Return current hero world position.
    #[must_use]
    pub fn hero_position(&self) -> Vec3 {
        self.app
            .world()
            .get::<Transform>(self.hero)
            .map(|t| t.translation)
            .unwrap_or(HERO_SPAWN)
    }

    /// Return current push-crate world position.
    #[must_use]
    pub fn crate_position(&self) -> Vec3 {
        self.app
            .world()
            .get::<Transform>(self.push_crate)
            .map(|t| t.translation)
            .unwrap_or(CRATE_SPAWN)
    }

    /// Return current moving platform world position.
    #[must_use]
    pub fn moving_platform_position(&self) -> Vec3 {
        self.app
            .world()
            .get::<Transform>(self.moving_platform)
            .map(|t| t.translation)
            .unwrap_or(Vec3::new(PLATFORM_MIN_X, PLATFORM_Y, PLATFORM_Z))
    }

    /// Return current NavMesh patrol guardian position.
    #[must_use]
    pub const fn guard_position(&self) -> Vec3 {
        self.guard_pos
    }

    /// Return whether the pressure plate is currently pressed.
    #[must_use]
    pub const fn is_plate_activated(&self) -> bool {
        self.plate_activated
    }

    /// Return whether the stone gate is open enough for passage.
    #[must_use]
    pub fn is_gate_opened(&self) -> bool {
        self.gate_open_ratio >= 0.85
    }

    /// Apply a discrete UI action to transition phase or reset the courtyard.
    pub fn apply_action(&mut self, action: UiAction) {
        match action {
            UiAction::StartGame => {
                if self.phase == GamePhase::Title {
                    self.phase = GamePhase::Playing;
                    self.pending_audio.push(AudioEvent::UiConfirm);
                }
            }
            UiAction::PauseGame => {
                if self.phase == GamePhase::Playing {
                    self.phase = GamePhase::Paused;
                    self.pending_audio.push(AudioEvent::UiConfirm);
                }
            }
            UiAction::ResumeGame => {
                if self.phase == GamePhase::Paused {
                    self.phase = GamePhase::Playing;
                    self.pending_audio.push(AudioEvent::UiConfirm);
                }
            }
            UiAction::ResetLevel => {
                let config = self.config;
                *self = Self::build_internal(config, GamePhase::Playing, HERO_SPAWN);
                self.pending_audio.push(AudioEvent::UiConfirm);
            }
            UiAction::ReturnToTitle => {
                let config = self.config;
                *self = Self::build_internal(config, GamePhase::Title, HERO_SPAWN);
                self.pending_audio.push(AudioEvent::UiConfirm);
            }
            UiAction::ToggleMute | UiAction::SetMasterVolume(_) | UiAction::QuitApp => {}
        }
    }

    /// Advance the simulation by variable frame `dt` using a fixed 60 Hz accumulator.
    pub fn tick(&mut self, dt: f32, input: &DioramaInput) -> SimulationStepOutput {
        if input.reset_pressed && matches!(self.phase, GamePhase::Playing | GamePhase::Paused) {
            self.apply_action(UiAction::ResetLevel);
        }

        let mut steps_executed = 0u32;
        if self.phase == GamePhase::Playing {
            let safe_dt = if dt.is_finite() && dt > 0.0 {
                dt.min(0.1)
            } else {
                0.0
            };
            let steps = self.clock.advance(safe_dt);
            for step_idx in 0..steps {
                if self.phase != GamePhase::Playing {
                    break;
                }
                let step_input = DioramaInput {
                    move_axis: input.move_axis,
                    jump_pressed: step_idx == 0 && input.jump_pressed,
                    confirm_pressed: false,
                    reset_pressed: false,
                    pause_pressed: false,
                };
                self.step_fixed_tick(&step_input);
                steps_executed += 1;
            }
        }

        let mut audio_events = Vec::with_capacity(self.pending_audio.len());
        audio_events.append(&mut self.pending_audio);

        SimulationStepOutput {
            steps_executed,
            hud: self.hud_snapshot(),
            scene: self.scene_snapshot(),
            audio_events,
        }
    }

    /// Advance exactly one deterministic 60 Hz tick (used directly by unit tests).
    pub fn step_fixed_tick(&mut self, input: &DioramaInput) {
        if self.phase != GamePhase::Playing {
            return;
        }
        self.sim_ticks = self.sim_ticks.saturating_add(1);
        self.elapsed_secs = self.sim_ticks as f32 * FIXED_DT;
        if self.crate_push_cooldown_ticks > 0 {
            self.crate_push_cooldown_ticks -= 1;
        }

        // 1. Update reciprocating moving platform position (pure arithmetic triangle wave).
        let plat_x = deterministic_platform_x(self.sim_ticks);
        if let Ok(mut pt) = self
            .app
            .world_mut()
            .get_mut::<Transform>(self.moving_platform)
        {
            pt.translation = Vec3::new(plat_x, PLATFORM_Y, PLATFORM_Z);
        }
        self.app
            .dirty_mut()
            .mark(DirtyDomain::Transform, self.moving_platform);

        // 2. Animate kinematic stone gate according to pressure plate state.
        let target_ratio = if self.plate_activated { 1.0 } else { 0.0 };
        if self.gate_open_ratio < target_ratio {
            self.gate_open_ratio = (self.gate_open_ratio + GATE_OPEN_SPEED * FIXED_DT).min(1.0);
        } else if self.gate_open_ratio > target_ratio {
            self.gate_open_ratio = (self.gate_open_ratio - GATE_CLOSE_SPEED * FIXED_DT).max(0.0);
        }
        let gate_y = GATE_CLOSED_POS.y + self.gate_open_ratio * GATE_LIFT_HEIGHT;
        if let Ok(mut gt) = self.app.world_mut().get_mut::<Transform>(self.stone_gate) {
            gt.translation = Vec3::new(GATE_CLOSED_POS.x, gate_y, GATE_CLOSED_POS.z);
        }
        self.app
            .dirty_mut()
            .mark(DirtyDomain::Transform, self.stone_gate);

        if self.is_gate_opened() && !self.gate_opened_announced {
            self.gate_opened_announced = true;
            self.pending_audio.push(AudioEvent::GateOpened);
        } else if !self.plate_activated && self.gate_open_ratio < 0.2 {
            self.gate_opened_announced = false;
        }

        // 3. Apply KCC movement, coyote/jump-buffer vertical motion, and facing yaw.
        let (grounded, coyote_ticks) = self
            .app
            .world()
            .get::<KccState>(self.hero)
            .map(|s| (s.grounded, s.coyote_ticks_remaining))
            .unwrap_or((false, 0));

        if input.jump_pressed && (grounded || coyote_ticks > 0) {
            self.vertical_vel = HERO_JUMP_VELOCITY;
            self.pending_audio.push(AudioEvent::Jump);
        } else if grounded && self.vertical_vel < 0.0 {
            self.vertical_vel = -0.35;
        } else {
            self.vertical_vel = (self.vertical_vel - GRAVITY * FIXED_DT).max(-14.0);
        }

        let move_axis = sanitize_move_axis(input.move_axis);
        if move_axis.length_squared() > 1e-4 {
            self.hero_yaw = move_axis.x.atan2(move_axis.y);
        }
        let desired_move = Vec3::new(
            move_axis.x * HERO_MOVE_SPEED * FIXED_DT,
            self.vertical_vel * FIXED_DT,
            move_axis.y * HERO_MOVE_SPEED * FIXED_DT,
        );

        if let Ok(mut kcc_in) = self.app.world_mut().get_mut::<KccInput>(self.hero) {
            kcc_in.desired_translation = desired_move;
            kcc_in.jump_pressed = input.jump_pressed;
            kcc_in.jump_velocity = HERO_JUMP_VELOCITY;
        }

        let prev_crate_pos = self.crate_position();

        // 4. Advance physics + engine subsystems by 1 deterministic fixed tick.
        self.app.step_fixed_ticks(1);

        // 5. Observe KCC landing, platform carry, and fall-out safety respawn.
        let now_grounded = self
            .app
            .world()
            .get::<KccState>(self.hero)
            .map(|s| {
                if s.last_platform_delta.length_squared() > 1e-6 {
                    self.platform_carry_ticks = self.platform_carry_ticks.saturating_add(1);
                }
                s.grounded
            })
            .unwrap_or(false);
        if !self.was_grounded && now_grounded && self.vertical_vel <= -2.0 {
            self.pending_audio.push(AudioEvent::Land);
        }
        self.was_grounded = now_grounded;

        let mut hero_pos = self.hero_position();
        if hero_pos.y < -3.0 {
            hero_pos = HERO_SPAWN;
            self.vertical_vel = 0.0;
            if let Ok(mut t) = self.app.world_mut().get_mut::<Transform>(self.hero) {
                t.translation = hero_pos;
            }
            self.app.dirty_mut().mark(DirtyDomain::Transform, self.hero);
        }

        // 6. Check crate movement audio & pressure plate activation.
        let crate_pos = self.crate_position();
        let crate_moved = Vec2::new(
            crate_pos.x - prev_crate_pos.x,
            crate_pos.z - prev_crate_pos.z,
        )
        .length();
        if crate_moved > 0.012 && self.crate_push_cooldown_ticks == 0 {
            self.pending_audio.push(AudioEvent::CratePush);
            self.crate_push_cooldown_ticks = 14;
        }

        let crate_dist_xz =
            Vec2::new(crate_pos.x - PLATE_POS.x, crate_pos.z - PLATE_POS.z).length();
        let hero_dist_xz = Vec2::new(hero_pos.x - PLATE_POS.x, hero_pos.z - PLATE_POS.z).length();
        let next_plate = crate_dist_xz <= PLATE_RADIUS || hero_dist_xz <= PLATE_RADIUS * 0.85;
        if next_plate != self.plate_activated {
            self.plate_activated = next_plate;
            self.pending_audio.push(if next_plate {
                AudioEvent::PlateActivated
            } else {
                AudioEvent::PlateReleased
            });
        }

        // 7. Check bonus relic pickup.
        if !self.relic_collected && hero_pos.distance(RELIC_POS) <= RELIC_PICKUP_RADIUS {
            self.relic_collected = true;
            self.pending_audio.push(AudioEvent::RelicCollected);
        }

        // 8. Step NavMesh patrol guardian around the central courtyard pillar.
        self.step_patrol_guard();

        // 9. Update spring-arm anti-clipping follow camera.
        let (cam_target, occluded) =
            compute_follow_camera(&mut self.spring_arm, &self.app, self.hero, hero_pos);
        self.camera_target = cam_target;
        self.camera_occluded = occluded;

        // 10. Check victory condition: gate open + hero reached northern sanctuary.
        let goal_dist_xz = Vec2::new(hero_pos.x - GOAL_POS.x, hero_pos.z - GOAL_POS.z).length();
        if self.is_gate_opened() && goal_dist_xz <= GOAL_RADIUS {
            self.phase = GamePhase::Victory;
            self.pending_audio.push(AudioEvent::Victory);
        }
    }

    fn step_patrol_guard(&mut self) {
        if let Some(nav) = self.app.resources_mut().get_mut::<NavRuntime>() {
            if nav.agent_state(self.nav_guard) == Some(AgentState::ReachedTarget) {
                self.guard_waypoint_idx = (self.guard_waypoint_idx + 1) % GUARD_WAYPOINTS.len();
                let _ = nav.set_agent_target(
                    self.nav_guard,
                    Some(GUARD_WAYPOINTS[self.guard_waypoint_idx]),
                );
            }
            let pos = nav.agent_position(self.nav_guard).unwrap_or(self.guard_pos);
            let vel = nav.desired_velocity(self.nav_guard).unwrap_or(Vec3::ZERO);
            let next_pos = pos + vel * FIXED_DT;
            let _ = nav.sync_agent_state(self.nav_guard, next_pos, vel);
            self.guard_pos = nav.agent_position(self.nav_guard).unwrap_or(next_pos);
            if vel.x * vel.x + vel.z * vel.z > 1e-4 {
                self.guard_yaw = vel.x.atan2(vel.z);
            }
        }
    }

    /// Build a read-only HUD snapshot for the current state.
    #[must_use]
    pub fn hud_snapshot(&self) -> HudSnapshot {
        let hero_grounded = self
            .app
            .world()
            .get::<KccState>(self.hero)
            .map(|s| s.grounded)
            .unwrap_or(false);
        HudSnapshot {
            phase: self.phase,
            elapsed_secs: self.elapsed_secs,
            sim_ticks: self.sim_ticks,
            hero_pos: self.hero_position(),
            hero_grounded,
            plate_activated: self.plate_activated,
            gate_opened: self.is_gate_opened(),
            gate_open_ratio: self.gate_open_ratio,
            relics_collected: u32::from(self.relic_collected),
            total_relics: 1,
            camera_occluded: self.camera_occluded,
            platform_carry_ticks: self.platform_carry_ticks,
        }
    }

    /// Build a read-only 3D render snapshot for the current state.
    #[must_use]
    pub fn scene_snapshot(&self) -> RenderSceneSnapshot {
        let hero_pos = self.hero_position();
        let (sin_y, cos_y) = self.hero_yaw.sin_cos();
        let lantern_offset = Vec3::new(
            0.45 * cos_y + 0.28 * sin_y,
            0.25,
            -0.45 * sin_y + 0.28 * cos_y,
        );
        let gate_pos = self
            .app
            .world()
            .get::<Transform>(self.stone_gate)
            .map(|t| t.translation)
            .unwrap_or(GATE_CLOSED_POS);
        let hero_grounded = self
            .app
            .world()
            .get::<KccState>(self.hero)
            .map(|s| s.grounded)
            .unwrap_or(false);

        RenderSceneSnapshot {
            phase: self.phase,
            sim_time_secs: self.elapsed_secs,
            hero_pos,
            hero_yaw: self.hero_yaw,
            lantern_pos: hero_pos + lantern_offset,
            hero_grounded,
            crate_pos: self.crate_position(),
            plate_pos: PLATE_POS,
            plate_radius: PLATE_RADIUS,
            plate_activated: self.plate_activated,
            gate_pos,
            gate_half_extents: GATE_HALF_EXTENTS,
            gate_open_ratio: self.gate_open_ratio,
            moving_platform_pos: self.moving_platform_position(),
            moving_platform_half_extents: PLATFORM_HALF_EXTENTS,
            relic_pos: RELIC_POS,
            relic_collected: self.relic_collected,
            goal_pos: GOAL_POS,
            goal_radius: GOAL_RADIUS,
            guard_pos: self.guard_pos,
            guard_yaw: self.guard_yaw,
            stair_steps: self.stair_steps.clone(),
            terrace_block: TERRACE_BLOCK,
            pillar_block: PILLAR_BLOCK,
            camera_target: self.camera_target,
        }
    }

    /// Build a combined initial/current snapshot pair without stepping time.
    #[must_use]
    pub fn snapshot(&self) -> SimulationStepOutput {
        SimulationStepOutput {
            steps_executed: 0,
            hud: self.hud_snapshot(),
            scene: self.scene_snapshot(),
            audio_events: Vec::new(),
        }
    }

    /// Compute a bit-exact BLAKE3 determinism hash covering engine world + puzzle state.
    #[must_use]
    pub fn compute_state_hash(&self) -> [u8; 32] {
        let layered = compute_layered_world_hash(&self.app);
        let mut hasher = Blake3Hasher::new();
        hasher.write_bytes(&layered.world_hash);
        hasher.write_u64(self.sim_ticks);
        hasher.write_u64(self.phase as u64);
        hasher.write_vec3(self.hero_position());
        hasher.write_vec3(self.crate_position());
        hasher.write_vec3(self.moving_platform_position());
        hasher.write_vec3(self.guard_pos);
        hasher.write_bool(self.plate_activated);
        hasher.write_f32(self.gate_open_ratio);
        hasher.write_bool(self.relic_collected);
        hasher.write_u64(u64::from(self.platform_carry_ticks));
        hasher.finalize()
    }
}

/// Pure arithmetic reciprocating X coordinate with zero transcendental drift.
/// Period is 240 ticks, sweeping linearly across `[PLATFORM_MIN_X, PLATFORM_MAX_X]`.
#[must_use]
pub fn deterministic_platform_x(tick: u64) -> f32 {
    let phase = tick % 240;
    let frac = if phase <= 120 {
        phase as f32 / 120.0
    } else {
        (240 - phase) as f32 / 120.0
    };
    PLATFORM_MIN_X + (PLATFORM_MAX_X - PLATFORM_MIN_X) * frac
}

fn sanitize_move_axis(axis: Vec2) -> Vec2 {
    if !axis.is_finite() {
        return Vec2::ZERO;
    }
    let len_sq = axis.length_squared();
    if len_sq > 1.0 {
        axis / len_sq.sqrt()
    } else {
        axis
    }
}

fn compute_follow_camera(
    spring_arm: &mut SpringArmState,
    app: &EngineApp,
    hero: Entity,
    hero_pos: Vec3,
) -> (CameraTarget, bool) {
    let anchor = hero_pos + Vec3::new(0.0, 1.35, 0.0);
    let arm_dir = Vec3::new(0.0, 0.62, 1.0).normalize();
    let cam_pos = if let Some(physics) = app.resources().get::<PhysicsWorld>() {
        resolve_spring_arm_with_physics(spring_arm, physics, Some(hero), anchor, arm_dir, FIXED_DT)
    } else {
        anchor + arm_dir * 10.5
    };
    let occluded = spring_arm.current_arm_len() < 9.5;
    (
        CameraTarget {
            focus: anchor,
            offset: cam_pos - anchor,
            shake_intensity: 0.0,
        },
        occluded,
    )
}

fn build_courtyard_navmesh() -> NavMeshAsset {
    let mut geom = NavMeshInputGeometry::new();
    // Main courtyard floor: X in [-11, 11], Z in [-4, 10], Y = 0.0.
    geom.add_horizontal_plate(-11.0, 11.0, -4.0, 10.0, 0.0);
    // Central courtyard pillar obstacle.
    geom.add_box(
        PILLAR_BLOCK.center - PILLAR_BLOCK.half_extents,
        PILLAR_BLOCK.center + PILLAR_BLOCK.half_extents,
    );

    let cfg = NavMeshBakeConfig {
        agent_radius: 0.4,
        agent_height: 1.8,
        walkable_climb: 0.4,
        walkable_slope_angle_rad: 45.0_f32.to_radians(),
        cell_size_fraction: 2.0,
        cell_height_fraction: 4.0,
        min_region_size: 4,
        merge_region_size: 12,
        max_vertices_per_polygon: 6,
        detail_sample_dist: 6.0,
        detail_sample_max_error: 1.0,
    };
    bake_navmesh(&geom, &cfg).expect("bake courtyard navmesh")
}
