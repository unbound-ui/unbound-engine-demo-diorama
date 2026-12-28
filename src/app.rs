use serde_json::{Value, json};
use unbound_app::capability::{CapabilityError, CapabilityResult, InvocationContext};
use unbound_app::{AppVersionInfo, CapabilityRegistrar, GracefulExitDecision};
use unbound_engine::gpu::ViewportId;
use unbound_engine::prelude::{
    AppContext, AppEvent, Application, Dim, DirtyFlags, EventOutcome, RawNodeDesc, ViewBuilder,
    Viewport3DDesc, ViewportBridge, ViewportBridgeConfig, mount_viewport_3d_with_overlay,
};

use crate::audio::{DioramaAudioEngine, auto_detect_procedural_audio, headless_procedural_audio};
use crate::contracts::{
    AudioEvent, DioramaInput, GamePhase, HudSnapshot, RenderSceneSnapshot, SimulationStepOutput,
    UiAction,
};
use crate::control_plane::{
    DioramaDebugCapabilityProvider, DioramaTimeMachine, diorama_app_version_info,
    dispatch_debug_capability, phase_as_str,
};
use crate::render::{BatchStats, DioramaSceneBatcher};
use crate::sim::{DioramaConfig, DioramaSimulation};
use crate::ui::{
    DioramaInputMapper, DioramaOverlayBuilder, DioramaStrings, DioramaUiController,
    LocalePreference, save_default_locale_preference, widget_keys,
};

pub const NODE_ROOT: u64 = 0x4449_4F52_9000;
pub const NODE_VIEWPORT: u64 = 0x4449_4F52_9001;
pub const NODE_OVERLAY_ROOT: u64 = 0x4449_4F52_9002;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1280.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 720.0;

#[derive(Debug)]
pub struct DioramaAppState {
    pub simulation: DioramaSimulation,
    pub renderer: DioramaSceneBatcher,
    pub bridge: ViewportBridge,
    pub ui_controller: DioramaUiController,
    pub input_mapper: DioramaInputMapper,
    pub audio: DioramaAudioEngine,
    pub last_hud: HudSnapshot,
    pub last_scene: RenderSceneSnapshot,
    pub last_batch_stats: BatchStats,
    pub last_steps_executed: u32,
    pub viewport_size: (f32, f32),
    pub quit_requested: bool,
    pub time_machine: DioramaTimeMachine,
    window_minimized: bool,
}

impl DioramaAppState {
    #[must_use]
    pub fn phase(&self) -> GamePhase {
        self.simulation.phase()
    }
}

#[derive(Debug, Clone)]
pub struct DioramaApp {
    config: DioramaConfig,
    bridge_config: ViewportBridgeConfig,
    force_headless_audio: bool,
    locale_preference: LocalePreference,
    persist_preferences: bool,
    debug_capabilities_enabled: bool,
}

impl Default for DioramaApp {
    fn default() -> Self {
        Self::new(DioramaConfig::default())
    }
}

impl DioramaApp {
    #[must_use]
    pub fn new(config: DioramaConfig) -> Self {
        Self {
            config,
            bridge_config: ViewportBridgeConfig::default(),
            force_headless_audio: false,
            locale_preference: LocalePreference::Auto,
            persist_preferences: true,
            debug_capabilities_enabled: false,
        }
    }

    #[must_use]
    pub fn new_headless(config: DioramaConfig) -> Self {
        Self {
            config,
            bridge_config: ViewportBridgeConfig::default(),
            force_headless_audio: true,
            locale_preference: LocalePreference::Auto,
            persist_preferences: false,
            debug_capabilities_enabled: false,
        }
    }

    #[must_use]
    pub fn with_locale_preference(mut self, preference: LocalePreference) -> Self {
        self.locale_preference = preference;
        self
    }

    #[must_use]
    pub const fn with_debug_capabilities(mut self, enabled: bool) -> Self {
        self.debug_capabilities_enabled = enabled;
        self
    }

    #[must_use]
    pub const fn debug_capabilities_enabled(&self) -> bool {
        self.debug_capabilities_enabled
    }

    #[must_use]
    pub fn build_version_info(&self) -> AppVersionInfo {
        diorama_app_version_info()
    }

    #[must_use]
    pub fn build_health_custom(&self, state: &DioramaAppState) -> Option<Value> {
        let hud = state.simulation.hud_snapshot();
        Some(json!({
            "phase": phase_as_str(hud.phase),
            "simTicks": hud.sim_ticks,
            "debugCapabilitiesEnabled": self.debug_capabilities_enabled,
            "quitRequested": state.quit_requested,
        }))
    }

    pub fn handle_graceful_exit_on_state(
        &self,
        state: &mut DioramaAppState,
        ctx: &mut AppContext,
    ) -> GracefulExitDecision {
        state.quit_requested = true;
        ctx.exit_app();
        GracefulExitDecision::Allow
    }

    pub fn dispatch_capability_on_state(
        &self,
        state: &mut DioramaAppState,
        method: &str,
        params: Value,
        _ctx: &InvocationContext,
        app_ctx: &mut AppContext,
    ) -> CapabilityResult {
        if !self.debug_capabilities_enabled {
            return Err(CapabilityError::not_found(
                format!(
                    "capability `{method}` is disabled unless --enable-debug-capabilities or --dev-ctl is passed"
                ),
                Some(method.to_owned()),
            ));
        }
        dispatch_debug_capability(state, method, params, app_ctx)
    }

    pub(crate) fn apply_ui_action_public(
        state: &mut DioramaAppState,
        action: UiAction,
        ctx: &mut AppContext,
    ) {
        Self::apply_ui_action(state, action, ctx);
    }

    pub(crate) fn sync_snapshot_public(
        state: &mut DioramaAppState,
        output: SimulationStepOutput,
        dt: f32,
        snap_camera: bool,
    ) {
        state.last_steps_executed = output.steps_executed;
        Self::route_audio_events(state, &output.audio_events);
        Self::sync_ui_and_render(state, output.scene, output.hud, dt, snap_camera);
    }

    fn sync_audio_mixer(state: &mut DioramaAppState) {
        state
            .audio
            .mixer_mut()
            .set_master_volume(state.ui_controller.master_volume());
        state.audio.mixer_mut().muted = state.ui_controller.is_muted();
    }

    fn route_audio_events(state: &mut DioramaAppState, events: &[AudioEvent]) {
        if events.is_empty() {
            return;
        }
        Self::sync_audio_mixer(state);
        state.audio.submit_events(events);
    }

    fn sync_ui_and_render(
        state: &mut DioramaAppState,
        scene: RenderSceneSnapshot,
        hud: HudSnapshot,
        dt: f32,
        snap_camera: bool,
    ) {
        state.ui_controller.sync_hud(&hud);
        if snap_camera {
            state.renderer.camera_rig_mut().snap_to(scene.camera_target);
            state.renderer.camera_rig_mut().clear_shake();
        } else {
            state.renderer.prepare_frame(&scene, dt);
        }
        state.last_batch_stats = state
            .renderer
            .sync_to_host_buffered(state.bridge.controller(), &scene);
        state.last_scene = scene;
        state.last_hud = hud;
    }

    fn apply_ui_action(state: &mut DioramaAppState, action: UiAction, ctx: &mut AppContext) {
        match action {
            UiAction::StartGame | UiAction::ResetLevel | UiAction::ReturnToTitle => {
                state.input_mapper.clear_held_keys();
                state.simulation.apply_action(action);
                let out = state.simulation.tick(0.0, &DioramaInput::default());
                state.last_steps_executed = out.steps_executed;
                Self::route_audio_events(state, &out.audio_events);
                Self::sync_ui_and_render(state, out.scene, out.hud, 0.0, true);
                if state.simulation.phase() == GamePhase::Playing && !state.window_minimized {
                    ctx.request_animation_frame();
                }
            }
            UiAction::PauseGame => {
                state.input_mapper.clear_held_keys();
                state.simulation.apply_action(action);
                let out = state.simulation.tick(0.0, &DioramaInput::default());
                state.last_steps_executed = out.steps_executed;
                Self::route_audio_events(state, &out.audio_events);
                Self::sync_ui_and_render(state, out.scene, out.hud, 0.0, false);
            }
            UiAction::ResumeGame => {
                state.simulation.apply_action(action);
                let out = state.simulation.tick(0.0, &DioramaInput::default());
                state.last_steps_executed = out.steps_executed;
                Self::route_audio_events(state, &out.audio_events);
                Self::sync_ui_and_render(state, out.scene, out.hud, 0.0, false);
                if state.simulation.phase() == GamePhase::Playing && !state.window_minimized {
                    ctx.request_animation_frame();
                }
            }
            UiAction::SetMasterVolume(_) | UiAction::ToggleMute => {
                Self::sync_audio_mixer(state);
                Self::route_audio_events(state, &[AudioEvent::UiConfirm]);
            }
            UiAction::QuitApp => {
                state.quit_requested = true;
                Self::route_audio_events(state, &[AudioEvent::UiConfirm]);
                ctx.exit_app();
            }
        }
    }

    fn drain_and_apply_ui_actions(state: &mut DioramaAppState, ctx: &mut AppContext) -> bool {
        let actions = state.ui_controller.drain_actions();
        if actions.is_empty() {
            return false;
        }
        for action in actions {
            Self::apply_ui_action(state, action, ctx);
        }
        true
    }

    fn step_simulation_frame(state: &mut DioramaAppState, dt: f32, ctx: &mut AppContext) {
        let safe_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            0.0
        };

        let raw_input = state.input_mapper.sample_and_clear_edges();
        let was_playing = state.simulation.phase() == GamePhase::Playing;

        state.ui_controller.handle_input_edges(&raw_input);
        let _ = Self::drain_and_apply_ui_actions(state, ctx);

        let is_playing = state.simulation.phase() == GamePhase::Playing;
        let sim_input = DioramaInput {
            move_axis: if is_playing {
                raw_input.move_axis
            } else {
                unbound_engine::core::Vec2::ZERO
            },
            jump_pressed: was_playing && is_playing && raw_input.jump_pressed,
            confirm_pressed: false,
            reset_pressed: false,
            pause_pressed: false,
        };

        let output = state.simulation.tick(safe_dt, &sim_input);
        if output.hud.phase == GamePhase::Victory {
            state.input_mapper.clear_held_keys();
        }
        state.last_steps_executed = output.steps_executed;
        Self::route_audio_events(state, &output.audio_events);
        Self::sync_ui_and_render(state, output.scene, output.hud, safe_dt, false);

        if state.simulation.phase() == GamePhase::Playing && !state.window_minimized {
            ctx.request_animation_frame();
        }
    }
}

impl Application for DioramaApp {
    type State = DioramaAppState;

    fn init(&mut self, ctx: &mut AppContext) -> Self::State {
        let bridge = ViewportBridge::new(self.bridge_config.clone());
        let viewport_id = ViewportId::new(self.bridge_config.viewport_id);
        let host_for_factory = bridge.controller().clone();
        ctx.register_viewport_pass_factory(viewport_id, move || {
            Box::new(host_for_factory.build_pass())
        });

        let simulation = DioramaSimulation::new(self.config);
        let mut renderer = DioramaSceneBatcher::new();
        let mut ui_controller =
            DioramaUiController::with_locale_preference(viewport_id, self.locale_preference);
        let audio = if self.force_headless_audio {
            headless_procedural_audio()
        } else {
            auto_detect_procedural_audio()
        };

        let initial = simulation.snapshot();
        ui_controller.sync_hud(&initial.hud);
        renderer
            .camera_rig_mut()
            .snap_to(initial.scene.camera_target);
        let last_batch_stats = renderer.sync_to_host_buffered(bridge.controller(), &initial.scene);

        ctx.request_animation_frame();

        DioramaAppState {
            simulation,
            renderer,
            bridge,
            ui_controller,
            input_mapper: DioramaInputMapper::new(),
            audio,
            last_hud: initial.hud,
            last_scene: initial.scene,
            last_batch_stats,
            last_steps_executed: 0,
            viewport_size: (DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT),
            quit_requested: false,
            time_machine: DioramaTimeMachine::new(self.config),
            window_minimized: false,
        }
    }

    fn reduce(
        &mut self,
        state: &mut Self::State,
        event: AppEvent,
        ctx: &mut AppContext,
    ) -> EventOutcome {
        match event {
            AppEvent::Key {
                key,
                pressed,
                modifiers,
            } => {
                state.input_mapper.on_key(key, pressed, modifiers);
                if pressed && state.simulation.phase() != GamePhase::Playing {
                    let edge_input = state.input_mapper.sample_and_clear_edges();
                    state.ui_controller.handle_input_edges(&edge_input);
                    if Self::drain_and_apply_ui_actions(state, ctx) {
                        return EventOutcome::new(DirtyFlags::ALL);
                    }
                }
                if state.simulation.phase() == GamePhase::Playing && !state.window_minimized {
                    ctx.request_animation_frame();
                }
                EventOutcome::new(DirtyFlags::PAINT)
            }
            AppEvent::Click { node, .. } => {
                if node == widget_keys::BTN_CYCLE_LANGUAGE {
                    let (next_pref, _resolved) = state.ui_controller.cycle_locale_preference();
                    if self.persist_preferences {
                        let _ = save_default_locale_preference(next_pref);
                    }
                    Self::route_audio_events(state, &[AudioEvent::UiConfirm]);
                    return EventOutcome::new(DirtyFlags::ALL);
                }
                if let Some(action) = ctx.action::<UiAction>(node) {
                    state.ui_controller.enqueue_action(action);
                } else {
                    let _ = state.ui_controller.on_widget_click(node);
                }
                if Self::drain_and_apply_ui_actions(state, ctx) {
                    EventOutcome::new(DirtyFlags::ALL)
                } else {
                    EventOutcome::new(DirtyFlags::NONE)
                }
            }
            AppEvent::Resize { size } => {
                if size.x.is_finite() && size.y.is_finite() && size.x > 0.0 && size.y > 0.0 {
                    state.viewport_size = (size.x, size.y);
                }
                EventOutcome::new(DirtyFlags::ALL)
            }
            AppEvent::WindowFocused(false) => {
                state.input_mapper.clear_held_keys();
                if state.simulation.phase() == GamePhase::Playing {
                    Self::apply_ui_action(state, UiAction::PauseGame, ctx);
                    return EventOutcome::new(DirtyFlags::ALL);
                }
                EventOutcome::new(DirtyFlags::NONE)
            }
            AppEvent::WindowMinimized(minimized) => {
                state.window_minimized = minimized;
                if minimized {
                    state.input_mapper.clear_held_keys();
                    if state.simulation.phase() == GamePhase::Playing {
                        Self::apply_ui_action(state, UiAction::PauseGame, ctx);
                        return EventOutcome::new(DirtyFlags::ALL);
                    }
                } else if state.simulation.phase() == GamePhase::Playing {
                    ctx.request_animation_frame();
                }
                EventOutcome::new(DirtyFlags::NONE)
            }
            AppEvent::CloseRequested => {
                state.quit_requested = true;
                ctx.exit_app();
                EventOutcome::new(DirtyFlags::NONE)
            }
            AppEvent::Tick { dt } => {
                Self::step_simulation_frame(state, dt, ctx);
                EventOutcome::new(DirtyFlags::ALL)
            }
            _ => EventOutcome::new(DirtyFlags::NONE),
        }
    }

    fn view(&mut self, state: &Self::State, view: &mut ViewBuilder<'_>) {
        let root_desc = RawNodeDesc::container()
            .column()
            .width(Dim::percent(100.0))
            .height(Dim::percent(100.0));

        let viewport_id = state.ui_controller.viewport_id();
        let strings = DioramaStrings::for_locale(state.ui_controller.active_locale());
        let vp_desc = Viewport3DDesc::new(viewport_id).with_alt(strings.viewport_alt);
        let vp_node_desc = RawNodeDesc::container()
            .width(Dim::percent(100.0))
            .height(Dim::percent(100.0));

        view.container(NODE_ROOT, root_desc, |root| {
            mount_viewport_3d_with_overlay(root, NODE_VIEWPORT, vp_node_desc, &vp_desc, |ov| {
                let overlay_shell = RawNodeDesc::container()
                    .absolute()
                    .width(Dim::percent(100.0))
                    .height(Dim::percent(100.0));
                ov.container(NODE_OVERLAY_ROOT, overlay_shell, |hud_layer| {
                    DioramaOverlayBuilder::new().build_for_controller(
                        &state.ui_controller,
                        &state.last_hud,
                        hud_layer,
                    );
                });
            });
        });
    }

    fn register_capabilities(&self, registrar: &mut CapabilityRegistrar) {
        if self.debug_capabilities_enabled {
            registrar.register_provider(DioramaDebugCapabilityProvider);
        }
    }

    fn on_capability(
        &mut self,
        state: &mut Self::State,
        method: &str,
        params: Value,
        ctx: &InvocationContext,
        app_ctx: &mut AppContext,
    ) -> CapabilityResult {
        self.dispatch_capability_on_state(state, method, params, ctx, app_ctx)
    }

    fn on_graceful_exit(
        &mut self,
        state: &mut Self::State,
        ctx: &mut AppContext,
    ) -> GracefulExitDecision {
        self.handle_graceful_exit_on_state(state, ctx)
    }

    fn on_health_check(&self, state: &Self::State, _ctx: &AppContext) -> Option<Value> {
        self.build_health_custom(state)
    }

    fn app_version_info(&self) -> Option<AppVersionInfo> {
        Some(self.build_version_info())
    }
}
