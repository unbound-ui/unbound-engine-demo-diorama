use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use unbound_app::capability::{
    CapabilityError, CapabilityHandler, CapabilityProvider, CapabilityRegistry, CapabilityResult,
    CapabilitySpec, ExecutionMode, InvocationContext,
};
use unbound_app::control_plane::{
    ControlPlaneConfig, ControlPlaneGateway, ControlPlanePolicy, ControlPlaneTransport, connect_ipc,
};
use unbound_app::control_plane_types::CommandRisk;
use unbound_app::{
    AppHealthSnapshot, AppVersionInfo, CAPABILITY_APP_CAPABILITIES, CAPABILITY_APP_GRACEFUL_EXIT,
    CAPABILITY_APP_HEALTH, CAPABILITY_APP_VERSION, GracefulExitDecision,
};
use unbound_engine::prelude::{AppContext, Vec2};
use unbound_mcp::McpCapabilityTier;

use crate::app::{DioramaApp, DioramaAppState};
use crate::contracts::{DioramaInput, GamePhase, UiAction};
use crate::sim::{DioramaConfig, DioramaSimulation, FIXED_DT};

pub const FLAG_ENABLE_DEBUG_CAPABILITIES: &str = "--enable-debug-capabilities";
pub const FLAG_DEV_CTL: &str = "--dev-ctl";
pub const FLAG_HEADLESS_CTL: &str = "--headless-ctl";
pub const FLAG_CONTROL_PLANE_RUNTIME_DIR: &str = "--control-plane-runtime-dir";
pub const FLAG_CONTROL_PLANE_HTTP: &str = "--control-plane-http";

pub const DIORAMA_APP_NAME: &str = "diorama-demo";
pub const DIORAMA_DEBUG_PROVIDER_ID: &str = "diorama.debug";
pub const DEFAULT_CONTROL_PLANE_QUEUE_CAPACITY: usize = 64;
pub const DEFAULT_CONTROL_PLANE_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_DEBUG_STEP_TICKS: u32 = 600;

pub const CAPABILITY_WORLD_SUMMARY: &str = "world.summary";
pub const CAPABILITY_WORLD_STEP_TICKS: &str = "world.step_ticks";
pub const CAPABILITY_WORLD_SET_PHASE: &str = "world.set_phase";
pub const CAPABILITY_INPUT_INJECT: &str = "input.inject";
pub const CAPABILITY_TIME_MACHINE_STATUS: &str = "time_machine.status";
pub const CAPABILITY_TIME_MACHINE_SNAPSHOT: &str = "time_machine.snapshot";
pub const CAPABILITY_TIME_MACHINE_SEEK: &str = "time_machine.seek";
pub const CAPABILITY_TIME_MACHINE_BRANCH: &str = "time_machine.branch";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DioramaLaunchOptions {
    pub debug_capabilities_enabled: bool,
    pub headless_ctl: bool,
    pub control_plane_runtime_dir: Option<PathBuf>,
    pub control_plane_http: bool,
}

impl DioramaLaunchOptions {
    #[must_use]
    pub fn from_env() -> Self {
        parse_launch_args(std::env::args_os().skip(1))
    }

    #[must_use]
    pub const fn with_debug_capabilities(mut self, enabled: bool) -> Self {
        self.debug_capabilities_enabled = enabled;
        self
    }
}

#[must_use]
pub fn parse_launch_args<I, S>(args: I) -> DioramaLaunchOptions
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut options = DioramaLaunchOptions::default();
    let mut iter = args.into_iter().map(Into::into);
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy();
        if text == FLAG_ENABLE_DEBUG_CAPABILITIES || text == FLAG_DEV_CTL {
            options.debug_capabilities_enabled = true;
        } else if text == FLAG_HEADLESS_CTL {
            options.headless_ctl = true;
        } else if text == FLAG_CONTROL_PLANE_HTTP {
            options.control_plane_http = true;
        } else if text == FLAG_CONTROL_PLANE_RUNTIME_DIR {
            if let Some(dir) = iter.next() {
                options.control_plane_runtime_dir = Some(PathBuf::from(dir));
            }
        } else if let Some(dir) = text.strip_prefix("--control-plane-runtime-dir=")
            && !dir.is_empty()
        {
            options.control_plane_runtime_dir = Some(PathBuf::from(dir));
        }
    }
    options
}

#[derive(Debug, Clone)]
pub enum TimeMachineAction {
    Ui(UiAction),
    Step(DioramaInput),
}

#[derive(Debug, Clone)]
pub struct TimeMachineSnapshot {
    pub id: u64,
    pub label: String,
    pub branch: String,
    pub sim_ticks: u64,
    pub phase: GamePhase,
    pub state_hash: String,
    pub history_len: usize,
}

#[derive(Debug, Clone)]
pub struct DioramaTimeMachine {
    config: DioramaConfig,
    branch: String,
    branch_count: u64,
    next_snapshot_id: u64,
    history: Vec<TimeMachineAction>,
    snapshots: Vec<TimeMachineSnapshot>,
}

impl DioramaTimeMachine {
    #[must_use]
    pub fn new(config: DioramaConfig) -> Self {
        Self {
            config,
            branch: "main".to_owned(),
            branch_count: 1,
            next_snapshot_id: 1,
            history: Vec::new(),
            snapshots: Vec::new(),
        }
    }

    pub fn record_ui_action(&mut self, action: UiAction) {
        self.history.push(TimeMachineAction::Ui(action));
    }

    pub fn record_step(&mut self, input: DioramaInput) {
        self.history.push(TimeMachineAction::Step(input));
    }

    #[must_use]
    pub fn branch_name(&self) -> &str {
        &self.branch
    }

    #[must_use]
    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    #[must_use]
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn capture_snapshot(
        &mut self,
        simulation: &DioramaSimulation,
        label: Option<String>,
    ) -> TimeMachineSnapshot {
        let id = self.next_snapshot_id;
        self.next_snapshot_id = self.next_snapshot_id.saturating_add(1);
        let hud = simulation.hud_snapshot();
        let snap = TimeMachineSnapshot {
            id,
            label: label.unwrap_or_else(|| format!("snap-{id}")),
            branch: self.branch.clone(),
            sim_ticks: hud.sim_ticks,
            phase: hud.phase,
            state_hash: format_hash_hex(&simulation.compute_state_hash()),
            history_len: self.history.len(),
        };
        self.snapshots.push(snap.clone());
        snap
    }

    pub fn seek_to_snapshot(
        &mut self,
        snapshot_id: Option<u64>,
    ) -> Result<(DioramaSimulation, u64), CapabilityError> {
        let target_len = match snapshot_id {
            None | Some(0) => 0,
            Some(id) => self
                .snapshots
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.history_len)
                .ok_or_else(|| {
                    CapabilityError::not_found(
                        format!("time_machine snapshot `{id}` not found"),
                        Some(CAPABILITY_TIME_MACHINE_SEEK.to_owned()),
                    )
                })?,
        };
        self.history.truncate(target_len);
        let sim = self.replay_history();
        let tick = sim.hud_snapshot().sim_ticks;
        Ok((sim, tick))
    }

    pub fn branch_from_snapshot(
        &mut self,
        snapshot_id: Option<u64>,
        branch_name: Option<String>,
    ) -> Result<(DioramaSimulation, String, u64), CapabilityError> {
        let (sim, tick) = self.seek_to_snapshot(snapshot_id)?;
        self.branch_count = self.branch_count.saturating_add(1);
        let next_branch = branch_name
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("branch-{}", self.branch_count));
        self.branch = next_branch.clone();
        Ok((sim, next_branch, tick))
    }

    fn replay_history(&self) -> DioramaSimulation {
        let mut sim = DioramaSimulation::new(self.config);
        for item in &self.history {
            match item {
                TimeMachineAction::Ui(action) => sim.apply_action(*action),
                TimeMachineAction::Step(input) => sim.step_fixed_tick(input),
            }
        }
        sim
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DioramaDebugCapabilityProvider;

impl CapabilityProvider for DioramaDebugCapabilityProvider {
    fn provider_id(&self) -> &str {
        DIORAMA_DEBUG_PROVIDER_ID
    }

    fn specs(&self) -> Vec<CapabilitySpec> {
        diorama_debug_capability_specs()
    }
}

#[must_use]
pub fn diorama_debug_capability_specs() -> Vec<CapabilitySpec> {
    let mut specs = Vec::with_capacity(8);

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_WORLD_SUMMARY,
        "Inspect current diorama simulation phase, tick count, positions, puzzle flags, and deterministic state hash",
        CommandRisk::ReadOnly,
        json!({
            "type": "object",
            "properties": {}
        }),
    ) {
        specs.push(
            spec.with_group("world")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_TIME_MACHINE_STATUS,
        "Inspect diorama debug time-machine branch, history depth, and saved snapshots",
        CommandRisk::ReadOnly,
        json!({
            "type": "object",
            "properties": {}
        }),
    ) {
        specs.push(
            spec.with_group("time_machine")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_INPUT_INJECT,
        "Inject a single deterministic input frame or UI action into the diorama simulation",
        CommandRisk::Mutating,
        json!({
            "type": "object",
            "properties": {
                "moveX": { "type": "number" },
                "moveY": { "type": "number" },
                "jump": { "type": "boolean" },
                "confirm": { "type": "boolean" },
                "reset": { "type": "boolean" },
                "pause": { "type": "boolean" },
                "action": {
                    "type": "string",
                    "enum": ["start", "pause", "resume", "reset", "title"]
                }
            }
        }),
    ) {
        specs.push(
            spec.with_group("input")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_WORLD_STEP_TICKS,
        "Advance diorama fixed-timestep simulation by a bounded number of ticks",
        CommandRisk::Mutating,
        json!({
            "type": "object",
            "properties": {
                "ticks": { "type": "integer", "minimum": 1, "maximum": 600 },
                "moveX": { "type": "number" },
                "moveY": { "type": "number" },
                "jump": { "type": "boolean" }
            }
        }),
    ) {
        specs.push(
            spec.with_group("world")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_WORLD_SET_PHASE,
        "Transition diorama game phase through a deterministic UI action",
        CommandRisk::Mutating,
        json!({
            "type": "object",
            "required": ["action"],
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["start", "pause", "resume", "reset", "title"]
                }
            }
        }),
    ) {
        specs.push(
            spec.with_group("world")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_TIME_MACHINE_SNAPSHOT,
        "Capture a deterministic debug snapshot of the diorama simulation timeline",
        CommandRisk::Mutating,
        json!({
            "type": "object",
            "properties": {
                "label": { "type": "string" }
            }
        }),
    ) {
        specs.push(
            spec.with_group("time_machine")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_TIME_MACHINE_SEEK,
        "Rewind and replay diorama simulation state to a recorded snapshot or tick 0",
        CommandRisk::Destructive,
        json!({
            "type": "object",
            "properties": {
                "snapshotId": { "type": "integer", "minimum": 0 }
            }
        }),
    ) {
        specs.push(
            spec.with_group("time_machine")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    if let Ok(spec) = CapabilitySpec::new(
        CAPABILITY_TIME_MACHINE_BRANCH,
        "Fork a new deterministic simulation timeline branch from a snapshot or tick 0",
        CommandRisk::Destructive,
        json!({
            "type": "object",
            "properties": {
                "snapshotId": { "type": "integer", "minimum": 0 },
                "name": { "type": "string" }
            }
        }),
    ) {
        specs.push(
            spec.with_group("time_machine")
                .with_execution_mode(ExecutionMode::Sync),
        );
    }

    specs
}

#[must_use]
pub fn phase_as_str(phase: GamePhase) -> &'static str {
    match phase {
        GamePhase::Title => "title",
        GamePhase::Playing => "playing",
        GamePhase::Paused => "paused",
        GamePhase::Victory => "victory",
    }
}

#[must_use]
pub fn format_hash_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[must_use]
pub fn build_world_summary_json(state: &DioramaAppState) -> Value {
    let hud = state.simulation.hud_snapshot();
    let scene = state.simulation.scene_snapshot();
    let hash = format_hash_hex(&state.simulation.compute_state_hash());
    json!({
        "phase": phase_as_str(hud.phase),
        "simTicks": hud.sim_ticks,
        "elapsedSecs": hud.elapsed_secs,
        "heroPos": [hud.hero_pos.x, hud.hero_pos.y, hud.hero_pos.z],
        "heroGrounded": hud.hero_grounded,
        "cratePos": [scene.crate_pos.x, scene.crate_pos.y, scene.crate_pos.z],
        "plateActivated": hud.plate_activated,
        "gateOpened": hud.gate_opened,
        "gateOpenRatio": hud.gate_open_ratio,
        "relicsCollected": hud.relics_collected,
        "totalRelics": hud.total_relics,
        "quitRequested": state.quit_requested,
        "stateHash": hash,
    })
}

fn parse_ui_action(name: &str) -> Result<UiAction, CapabilityError> {
    match name {
        "start" | "start_game" => Ok(UiAction::StartGame),
        "pause" | "pause_game" => Ok(UiAction::PauseGame),
        "resume" | "resume_game" => Ok(UiAction::ResumeGame),
        "reset" | "reset_level" => Ok(UiAction::ResetLevel),
        "title" | "return_to_title" => Ok(UiAction::ReturnToTitle),
        other => Err(CapabilityError::invalid_input(format!(
            "unsupported diorama action `{other}`"
        ))),
    }
}

pub fn dispatch_debug_capability(
    state: &mut DioramaAppState,
    method: &str,
    params: Value,
    app_ctx: &mut AppContext,
) -> CapabilityResult {
    match method {
        CAPABILITY_WORLD_SUMMARY => Ok(build_world_summary_json(state)),
        CAPABILITY_TIME_MACHINE_STATUS => Ok(json!({
            "branch": state.time_machine.branch_name(),
            "simTicks": state.simulation.hud_snapshot().sim_ticks,
            "phase": phase_as_str(state.simulation.phase()),
            "historyLen": state.time_machine.history_len(),
            "snapshotCount": state.time_machine.snapshot_count(),
        })),
        CAPABILITY_INPUT_INJECT => {
            if let Some(action_name) = params.get("action").and_then(Value::as_str) {
                let action = parse_ui_action(action_name)?;
                state.time_machine.record_ui_action(action);
                DioramaApp::apply_ui_action_public(state, action, app_ctx);
                return Ok(json!({
                    "appliedAction": action_name,
                    "world": build_world_summary_json(state),
                }));
            }
            let move_x = params
                .get("moveX")
                .or_else(|| params.get("move_x"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            let move_y = params
                .get("moveY")
                .or_else(|| params.get("move_y"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            let input = DioramaInput {
                move_axis: Vec2::new(move_x.clamp(-1.0, 1.0), move_y.clamp(-1.0, 1.0)),
                jump_pressed: params.get("jump").and_then(Value::as_bool).unwrap_or(false),
                confirm_pressed: params
                    .get("confirm")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                reset_pressed: params
                    .get("reset")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                pause_pressed: params
                    .get("pause")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };
            state.time_machine.record_step(input);
            state.simulation.step_fixed_tick(&input);
            let snapshot = state.simulation.snapshot();
            DioramaApp::sync_snapshot_public(state, snapshot, FIXED_DT, false);
            Ok(json!({
                "injected": true,
                "world": build_world_summary_json(state),
            }))
        }
        CAPABILITY_WORLD_STEP_TICKS => {
            let ticks = params.get("ticks").and_then(Value::as_u64).unwrap_or(1);
            if ticks == 0 || ticks > u64::from(MAX_DEBUG_STEP_TICKS) {
                return Err(CapabilityError::invalid_input(format!(
                    "`ticks` must be within 1..={MAX_DEBUG_STEP_TICKS}"
                )));
            }
            let move_x = params
                .get("moveX")
                .or_else(|| params.get("move_x"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            let move_y = params
                .get("moveY")
                .or_else(|| params.get("move_y"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            let jump = params.get("jump").and_then(Value::as_bool).unwrap_or(false);
            let input = DioramaInput {
                move_axis: Vec2::new(move_x.clamp(-1.0, 1.0), move_y.clamp(-1.0, 1.0)),
                jump_pressed: jump,
                confirm_pressed: false,
                reset_pressed: false,
                pause_pressed: false,
            };
            for _ in 0..ticks {
                state.time_machine.record_step(input);
                state.simulation.step_fixed_tick(&input);
            }
            let snapshot = state.simulation.snapshot();
            DioramaApp::sync_snapshot_public(state, snapshot, FIXED_DT, false);
            Ok(json!({
                "stepsExecuted": ticks,
                "world": build_world_summary_json(state),
            }))
        }
        CAPABILITY_WORLD_SET_PHASE => {
            let action_name = params
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| CapabilityError::invalid_input("missing required `action`"))?;
            let action = parse_ui_action(action_name)?;
            state.time_machine.record_ui_action(action);
            DioramaApp::apply_ui_action_public(state, action, app_ctx);
            Ok(json!({
                "action": action_name,
                "world": build_world_summary_json(state),
            }))
        }
        CAPABILITY_TIME_MACHINE_SNAPSHOT => {
            let label = params
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let snap = state
                .time_machine
                .capture_snapshot(&state.simulation, label);
            Ok(json!({
                "snapshotId": snap.id,
                "label": snap.label,
                "branch": snap.branch,
                "simTicks": snap.sim_ticks,
                "phase": phase_as_str(snap.phase),
                "stateHash": snap.state_hash,
            }))
        }
        CAPABILITY_TIME_MACHINE_SEEK => {
            let snapshot_id = params
                .get("snapshotId")
                .or_else(|| params.get("snapshot_id"))
                .and_then(Value::as_u64);
            let (sim, tick) = state.time_machine.seek_to_snapshot(snapshot_id)?;
            state.simulation = sim;
            let snapshot = state.simulation.snapshot();
            DioramaApp::sync_snapshot_public(state, snapshot, 0.0, true);
            Ok(json!({
                "rewoundToTick": tick,
                "branch": state.time_machine.branch_name(),
                "world": build_world_summary_json(state),
            }))
        }
        CAPABILITY_TIME_MACHINE_BRANCH => {
            let snapshot_id = params
                .get("snapshotId")
                .or_else(|| params.get("snapshot_id"))
                .and_then(Value::as_u64);
            let branch_name = params
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let (sim, branch, tick) = state
                .time_machine
                .branch_from_snapshot(snapshot_id, branch_name)?;
            state.simulation = sim;
            let snapshot = state.simulation.snapshot();
            DioramaApp::sync_snapshot_public(state, snapshot, 0.0, true);
            Ok(json!({
                "branch": branch,
                "branchTick": tick,
                "world": build_world_summary_json(state),
            }))
        }
        other => Err(CapabilityError::not_found(
            format!("unknown debug capability `{other}`"),
            Some(other.to_owned()),
        )),
    }
}

#[derive(Debug, Clone)]
pub struct DioramaControlPlaneConfig {
    pub app_name: String,
    pub transport: ControlPlaneTransport,
    pub http_loopback: bool,
    pub no_auth: bool,
    pub runtime_dir: Option<PathBuf>,
    pub headless: bool,
    pub debug_capabilities_enabled: bool,
    pub queue_capacity: usize,
    pub request_timeout: Duration,
}

impl Default for DioramaControlPlaneConfig {
    fn default() -> Self {
        Self {
            app_name: DIORAMA_APP_NAME.to_owned(),
            transport: ControlPlaneTransport::LocalIpc,
            http_loopback: false,
            no_auth: false,
            runtime_dir: None,
            headless: true,
            debug_capabilities_enabled: false,
            queue_capacity: DEFAULT_CONTROL_PLANE_QUEUE_CAPACITY,
            request_timeout: DEFAULT_CONTROL_PLANE_REQUEST_TIMEOUT,
        }
    }
}

impl DioramaControlPlaneConfig {
    #[must_use]
    pub fn with_app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = name.into();
        self
    }

    #[must_use]
    pub const fn with_transport(mut self, transport: ControlPlaneTransport) -> Self {
        self.transport = transport;
        self
    }

    #[must_use]
    pub const fn with_http_loopback(mut self, enabled: bool) -> Self {
        self.http_loopback = enabled;
        self
    }

    #[must_use]
    pub const fn with_no_auth(mut self, no_auth: bool) -> Self {
        self.no_auth = no_auth;
        self
    }

    #[must_use]
    pub fn with_runtime_dir(mut self, dir: PathBuf) -> Self {
        self.runtime_dir = Some(dir);
        self
    }

    #[must_use]
    pub const fn with_headless(mut self, headless: bool) -> Self {
        self.headless = headless;
        self
    }

    #[must_use]
    pub const fn with_debug_capabilities(mut self, enabled: bool) -> Self {
        self.debug_capabilities_enabled = enabled;
        self
    }

    #[must_use]
    pub fn with_queue_capacity(mut self, queue_capacity: usize) -> Self {
        self.queue_capacity = queue_capacity.max(1);
        self
    }

    #[must_use]
    pub const fn with_request_timeout(mut self, request_timeout: Duration) -> Self {
        self.request_timeout = request_timeout;
        self
    }
}

struct PendingCapabilityCall {
    method: String,
    ctx: InvocationContext,
    params: Value,
    reply_tx: mpsc::Sender<CapabilityResult>,
}

struct QueuedDioramaCapabilityHandler {
    capability_name: String,
    tx: SyncSender<PendingCapabilityCall>,
    closed: Arc<AtomicBool>,
    seq: Arc<AtomicU64>,
    timeout: Duration,
}

impl CapabilityHandler for QueuedDioramaCapabilityHandler {
    fn invoke(&self, ctx: &InvocationContext, params: Value) -> CapabilityResult {
        if self.closed.load(Ordering::SeqCst) {
            return Err(CapabilityError::busy(
                format!(
                    "diorama control plane host is shutting down for `{}`",
                    self.capability_name
                ),
                Some(50),
            ));
        }

        let (reply_tx, reply_rx) = mpsc::channel();
        let mut invocation = ctx.clone();
        if invocation.request_id.trim().is_empty() {
            invocation.request_id = format!("cp-{}", self.seq.fetch_add(1, Ordering::Relaxed) + 1);
        }
        let call = PendingCapabilityCall {
            method: self.capability_name.clone(),
            ctx: invocation,
            params,
            reply_tx,
        };

        match self.tx.try_send(call) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                return Err(CapabilityError::busy(
                    format!(
                        "diorama slow-path queue is full for `{}`",
                        self.capability_name
                    ),
                    Some(16),
                ));
            }
            Err(TrySendError::Disconnected(_)) => {
                return Err(CapabilityError::busy(
                    format!(
                        "diorama control plane host disconnected for `{}`",
                        self.capability_name
                    ),
                    Some(50),
                ));
            }
        }

        match reply_rx.recv_timeout(self.timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(CapabilityError::busy(
                format!(
                    "diorama capability `{}` timed out waiting for frame boundary",
                    self.capability_name
                ),
                Some(50),
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(CapabilityError::busy(
                format!(
                    "diorama host closed before completing `{}`",
                    self.capability_name
                ),
                Some(50),
            )),
        }
    }
}

pub struct DioramaControlPlaneHost {
    gateway: ControlPlaneGateway,
    rx: Mutex<Receiver<PendingCapabilityCall>>,
    closed: Arc<AtomicBool>,
    started_at: Instant,
    frame_count: AtomicU64,
    headless: bool,
    debug_capabilities_enabled: bool,
}

impl DioramaControlPlaneHost {
    pub fn start(config: DioramaControlPlaneConfig) -> io::Result<Self> {
        let mut gw_cfg = ControlPlaneConfig::default()
            .with_app_name(config.app_name.clone())
            .with_policy(ControlPlanePolicy::Enabled)
            .with_transport(config.transport)
            .with_http_loopback(config.http_loopback)
            .with_no_auth(config.no_auth)
            .with_headless(config.headless)
            .with_test_injectors(config.debug_capabilities_enabled);
        if let Some(dir) = config.runtime_dir {
            gw_cfg = gw_cfg.with_runtime_dir(dir);
        }

        let gateway = ControlPlaneGateway::start(gw_cfg)?;
        let (tx, rx) = mpsc::sync_channel(config.queue_capacity.max(1));
        let closed = Arc::new(AtomicBool::new(false));
        let seq = Arc::new(AtomicU64::new(0));

        for builtin_name in [
            CAPABILITY_APP_VERSION,
            CAPABILITY_APP_HEALTH,
            CAPABILITY_APP_GRACEFUL_EXIT,
        ] {
            let handler = Arc::new(QueuedDioramaCapabilityHandler {
                capability_name: builtin_name.to_owned(),
                tx: tx.clone(),
                closed: Arc::clone(&closed),
                seq: Arc::clone(&seq),
                timeout: config.request_timeout,
            });
            gateway
                .register_capability_handler(builtin_name, handler)
                .map_err(|err| io::Error::other(err.to_string()))?;
        }

        if config.debug_capabilities_enabled {
            let provider = DioramaDebugCapabilityProvider;
            gateway
                .register_capability_provider(&provider)
                .map_err(|err| io::Error::other(err.to_string()))?;
            for spec in provider.specs() {
                let handler = Arc::new(QueuedDioramaCapabilityHandler {
                    capability_name: spec.name.clone(),
                    tx: tx.clone(),
                    closed: Arc::clone(&closed),
                    seq: Arc::clone(&seq),
                    timeout: config.request_timeout,
                });
                gateway
                    .register_capability_handler(&spec.name, handler)
                    .map_err(|err| io::Error::other(err.to_string()))?;
            }
        } else {
            gateway.mcp_policy().update(|policy| {
                policy.disable_tier(&McpCapabilityTier::Write);
                policy.disable_tier(&McpCapabilityTier::UiControl);
            });
        }

        Ok(Self {
            gateway,
            rx: Mutex::new(rx),
            closed,
            started_at: Instant::now(),
            frame_count: AtomicU64::new(0),
            headless: config.headless,
            debug_capabilities_enabled: config.debug_capabilities_enabled,
        })
    }

    #[must_use]
    pub const fn gateway(&self) -> &ControlPlaneGateway {
        &self.gateway
    }

    #[must_use]
    pub fn ipc_endpoint(&self) -> Option<&str> {
        self.gateway.ipc_endpoint()
    }

    #[must_use]
    pub fn tcp_addr(&self) -> Option<SocketAddr> {
        self.gateway.tcp_addr()
    }

    #[must_use]
    pub fn token(&self) -> Option<&str> {
        self.gateway.token()
    }

    #[must_use]
    pub const fn debug_capabilities_enabled(&self) -> bool {
        self.debug_capabilities_enabled
    }

    #[must_use]
    pub fn capability_registry_snapshot(&self) -> CapabilityRegistry {
        self.gateway.capability_registry_snapshot()
    }

    pub fn poll_and_dispatch(
        &self,
        app: &DioramaApp,
        state: &mut DioramaAppState,
        app_ctx: &mut AppContext,
    ) -> usize {
        self.poll_and_dispatch_bounded(app, state, app_ctx, usize::MAX)
    }

    pub fn poll_and_dispatch_bounded(
        &self,
        app: &DioramaApp,
        state: &mut DioramaAppState,
        app_ctx: &mut AppContext,
        max_items: usize,
    ) -> usize {
        self.frame_count.fetch_add(1, Ordering::Relaxed);
        let mut processed = 0;
        let Ok(rx) = self.rx.lock() else {
            return 0;
        };
        while processed < max_items {
            let Ok(call) = rx.try_recv() else {
                break;
            };
            let result =
                self.execute_call(app, state, app_ctx, &call.method, &call.ctx, call.params);
            let _ = call.reply_tx.send(result);
            processed += 1;
        }
        processed
    }

    fn execute_call(
        &self,
        app: &DioramaApp,
        state: &mut DioramaAppState,
        app_ctx: &mut AppContext,
        method: &str,
        ctx: &InvocationContext,
        params: Value,
    ) -> CapabilityResult {
        match method {
            CAPABILITY_APP_VERSION => {
                let info = app.build_version_info();
                serde_json::to_value(info).map_err(|err| {
                    CapabilityError::internal(format!("failed to serialize app version: {err}"))
                })
            }
            CAPABILITY_APP_HEALTH => {
                let custom = app.build_health_custom(state);
                let uptime_ms = self.started_at.elapsed().as_millis() as u64;
                let frame_count = self.frame_count.load(Ordering::Relaxed);
                let snap = AppHealthSnapshot::ok(uptime_ms, frame_count, 1, self.headless, custom);
                serde_json::to_value(snap).map_err(|err| {
                    CapabilityError::internal(format!("failed to serialize app health: {err}"))
                })
            }
            CAPABILITY_APP_GRACEFUL_EXIT => {
                let reason = params
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match app.handle_graceful_exit_on_state(state, app_ctx) {
                    GracefulExitDecision::Allow => Ok(json!({
                        "accepted": true,
                        "exiting": true,
                        "reason": reason,
                    })),
                    GracefulExitDecision::Deny(err) => Err(err),
                }
            }
            CAPABILITY_APP_CAPABILITIES => Err(CapabilityError::internal(
                "app.capabilities is handled directly by ControlPlaneGateway",
            )),
            other => app.dispatch_capability_on_state(state, other, params, ctx, app_ctx),
        }
    }
}

impl Drop for DioramaControlPlaneHost {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[must_use]
pub fn diorama_app_version_info() -> AppVersionInfo {
    AppVersionInfo::new(DIORAMA_APP_NAME, env!("CARGO_PKG_VERSION"))
}

pub fn send_local_ipc_http_request(
    endpoint: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&[u8]>,
) -> io::Result<(u16, Value)> {
    let mut stream = connect_ipc(endpoint, DEFAULT_CONTROL_PLANE_REQUEST_TIMEOUT)?;
    let body_bytes = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n",
        body_bytes.len()
    );
    if !body_bytes.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
    }
    if let Some(tok) = token {
        req.push_str("Authorization: Bearer ");
        req.push_str(tok);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes)?;
    }
    stream.flush()?;

    let mut response = Vec::new();
    stream.read_to_end(&mut response)?;
    let header_end = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed HTTP response"))?;
    let header_str = std::str::from_utf8(&response[..header_end])
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let status = header_str
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing HTTP status code"))?;
    let payload_slice = &response[header_end + 4..];
    let json_val = if payload_slice.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(payload_slice)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?
    };
    Ok((status, json_val))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_default_to_debug_capabilities_disabled() {
        let opts = parse_launch_args(["--unknown", "--headless-ctl"]);
        assert!(!opts.debug_capabilities_enabled);
        assert!(opts.headless_ctl);
    }

    #[test]
    fn launch_args_enable_debug_capabilities_for_both_explicit_flags() {
        let opts_long = parse_launch_args([FLAG_ENABLE_DEBUG_CAPABILITIES]);
        assert!(opts_long.debug_capabilities_enabled);

        let opts_short = parse_launch_args([FLAG_DEV_CTL]);
        assert!(opts_short.debug_capabilities_enabled);
    }

    #[test]
    fn debug_provider_maps_three_risk_tiers_and_dot_to_underscore_mcp_names() {
        let specs = diorama_debug_capability_specs();
        assert_eq!(specs.len(), 8);

        let mut read_only = 0usize;
        let mut mutating = 0usize;
        let mut destructive = 0usize;
        for spec in &specs {
            assert!(spec.name.contains('.'));
            assert_eq!(spec.mcp_tool_name(), spec.name.replace('.', "_"));
            match spec.risk {
                CommandRisk::ReadOnly => read_only += 1,
                CommandRisk::Mutating => mutating += 1,
                CommandRisk::Destructive => destructive += 1,
            }
        }
        assert_eq!(read_only, 2);
        assert_eq!(mutating, 4);
        assert_eq!(destructive, 2);
    }
}
