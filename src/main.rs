use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use diorama_demo::control_plane::{
    DIORAMA_APP_NAME, DioramaControlPlaneConfig, DioramaControlPlaneHost, DioramaLaunchOptions,
};
use diorama_demo::ui::{DioramaStrings, load_default_locale_preference};
use diorama_demo::{DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, DioramaApp, DioramaConfig};
use serde_json::{Value, json};
use unbound_app::capability::{CapabilityResult, CapabilitySpec, InvocationContext};
use unbound_app::control_plane::{ControlPlaneConfig, ControlPlanePolicy, ControlPlaneTransport};
use unbound_app::prelude::{
    AppContext, AppEvent, Application, DirtyFlags, EventOutcome, ExternalDragHudContext,
    ExternalDragHudOverride, LayoutQuery, LifecycleEvent, ScaleOsdFrame, Vec2, ViewBuilder,
    WindowedRunOptions,
};
use unbound_app::{
    AppVersionInfo, CapabilityRegistrar, GracefulExitDecision, run_windowed_with_options,
};
use unbound_engine::game_host::{GameHostApp, GameHostState, format_startup_error_diagnostic};
use unbound_engine::prelude::{CrashPreset, CrashRuntime, GameWindowConfig, GameWindowMode};

fn default_crash_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("diorama-demo").join("crashes")
}

fn build_game_window_config(title: &str) -> GameWindowConfig {
    GameWindowConfig::new(title)
        .with_size(DEFAULT_WINDOW_WIDTH as u32, DEFAULT_WINDOW_HEIGHT as u32)
        .with_mode(GameWindowMode::BorderlessWindowed)
        .with_crash_preset(CrashPreset::BareSurface)
}

struct DioramaWindowHost {
    inner: GameHostApp<DioramaApp>,
}

impl Application for DioramaWindowHost {
    type State = GameHostState<diorama_demo::DioramaAppState>;

    fn init(&mut self, ctx: &mut AppContext) -> Self::State {
        self.inner.init(ctx)
    }

    fn reduce(
        &mut self,
        state: &mut Self::State,
        event: AppEvent,
        ctx: &mut AppContext,
    ) -> EventOutcome {
        self.inner.reduce(state, event, ctx)
    }

    fn lifecycle(&mut self, state: &mut Self::State, event: LifecycleEvent) -> DirtyFlags {
        self.inner.lifecycle(state, event)
    }

    fn view(&mut self, state: &Self::State, view: &mut ViewBuilder<'_>) {
        self.inner.view(state, view);
    }

    fn draw_scale_osd(
        &mut self,
        state: &Self::State,
        frame: &ScaleOsdFrame,
        view: &mut ViewBuilder<'_>,
    ) -> bool {
        self.inner.draw_scale_osd(state, frame, view)
    }

    fn override_external_drag_hud(
        &mut self,
        state: &Self::State,
        hud_ctx: &ExternalDragHudContext<'_>,
    ) -> ExternalDragHudOverride {
        self.inner.override_external_drag_hud(state, hud_ctx)
    }

    fn on_after_layout(
        &mut self,
        state: &mut Self::State,
        layout: &LayoutQuery<'_>,
        ctx: &mut AppContext,
    ) -> DirtyFlags {
        self.inner.on_after_layout(state, layout, ctx)
    }

    fn snapshot_state(&self, state: &Self::State) -> Option<Arc<dyn Any>> {
        self.inner.snapshot_state(state)
    }

    fn restore_state(&mut self, state: &mut Self::State, snapshot: &dyn Any) {
        self.inner.restore_state(state, snapshot);
    }

    fn on_app_exit(&mut self, state: &mut Self::State, ctx: &mut AppContext) {
        self.inner.on_app_exit(state, ctx);
    }

    fn capabilities(&self) -> Vec<CapabilitySpec> {
        self.inner.inner().capabilities()
    }

    fn register_capabilities(&self, registrar: &mut CapabilityRegistrar) {
        self.inner.inner().register_capabilities(registrar);
    }

    fn on_capability(
        &mut self,
        state: &mut Self::State,
        method: &str,
        params: Value,
        ctx: &InvocationContext,
        app_ctx: &mut AppContext,
    ) -> CapabilityResult {
        self.inner.inner().dispatch_capability_on_state(
            &mut state.inner,
            method,
            params,
            ctx,
            app_ctx,
        )
    }

    fn on_graceful_exit(
        &mut self,
        state: &mut Self::State,
        ctx: &mut AppContext,
    ) -> GracefulExitDecision {
        self.inner
            .inner()
            .handle_graceful_exit_on_state(&mut state.inner, ctx)
    }

    fn on_health_check(&self, state: &Self::State, _ctx: &AppContext) -> Option<Value> {
        self.inner.inner().build_health_custom(&state.inner)
    }

    fn app_version_info(&self) -> Option<AppVersionInfo> {
        Some(self.inner.inner().build_version_info())
    }
}

fn run_headless_control_plane(launch: &DioramaLaunchOptions) -> std::io::Result<()> {
    let mut cp_cfg = DioramaControlPlaneConfig::default()
        .with_app_name(DIORAMA_APP_NAME)
        .with_headless(true)
        .with_debug_capabilities(launch.debug_capabilities_enabled)
        .with_transport(ControlPlaneTransport::LocalIpc)
        .with_http_loopback(launch.control_plane_http);
    if let Some(dir) = &launch.control_plane_runtime_dir {
        cp_cfg = cp_cfg.with_runtime_dir(dir.clone());
    }

    let host = DioramaControlPlaneHost::start(cp_cfg)?;
    let mut app = DioramaApp::new_headless(DioramaConfig::default())
        .with_debug_capabilities(launch.debug_capabilities_enabled);
    let mut ctx = AppContext::new(Vec2::new(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT));
    let mut state = app.init(&mut ctx);

    let ready = json!({
        "ready": true,
        "appName": DIORAMA_APP_NAME,
        "ipcEndpoint": host.ipc_endpoint(),
        "tcpAddr": host.tcp_addr().map(|addr| addr.to_string()),
        "token": host.token(),
        "debugCapabilitiesEnabled": launch.debug_capabilities_enabled,
    });
    println!("{ready}");

    let tick_interval = Duration::from_millis(16);
    let mut last_tick = Instant::now();
    while !state.quit_requested {
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().min(0.1);
        last_tick = now;
        let _ = host.poll_and_dispatch(&app, &mut state, &mut ctx);
        if state.quit_requested {
            break;
        }
        let _ = app.reduce(&mut state, AppEvent::Tick { dt }, &mut ctx);
        std::thread::sleep(tick_interval);
    }
    Ok(())
}

fn main() {
    let launch = DioramaLaunchOptions::from_env();
    let crash_dir = default_crash_dir();
    let _ = std::fs::create_dir_all(&crash_dir);
    let _crash_runtime = CrashRuntime::builder("diorama-demo", crash_dir)
        .app_version(env!("CARGO_PKG_VERSION"))
        .preset(CrashPreset::BareSurface)
        .issue_url("https://github.com/unbound-ui/unbound-engine-demo-diorama/issues/new")
        .install();

    if launch.headless_ctl {
        if let Err(err) = run_headless_control_plane(&launch) {
            eprintln!("Failed to run Unbound Diorama headless control plane: {err}");
            std::process::exit(1);
        }
        return;
    }

    let locale_pref = load_default_locale_preference();
    let active_locale = locale_pref.apply_global();
    let strings = DioramaStrings::for_locale(active_locale);
    let config = build_game_window_config(strings.window_title);
    let diag_config = config.clone();
    let app = DioramaApp::default()
        .with_locale_preference(locale_pref)
        .with_debug_capabilities(launch.debug_capabilities_enabled);

    let host_capabilities = config.host_capabilities();
    let window_config = config.to_window_config();
    let raw_options = config.into_run_options(app);
    let host_app = DioramaWindowHost {
        inner: raw_options.app,
    };
    let mut cp_config = ControlPlaneConfig::default()
        .with_app_name(DIORAMA_APP_NAME)
        .with_policy(ControlPlanePolicy::Enabled)
        .with_transport(ControlPlaneTransport::LocalIpc)
        .with_http_loopback(launch.control_plane_http)
        .with_test_injectors(launch.debug_capabilities_enabled);
    if let Some(dir) = launch.control_plane_runtime_dir {
        cp_config = cp_config.with_runtime_dir(dir);
    }

    let options = WindowedRunOptions::with_capabilities(host_capabilities, window_config, host_app)
        .with_control_plane_config(cp_config);
    if let Err(err) = run_windowed_with_options(options) {
        eprintln!("{}", format_startup_error_diagnostic(&diag_config, &err));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_window_config_uses_bare_surface_game_host_defaults() {
        let config = build_game_window_config("Unbound Diorama");
        assert_eq!(config.title, "Unbound Diorama");
        assert_eq!(config.width, DEFAULT_WINDOW_WIDTH as u32);
        assert_eq!(config.height, DEFAULT_WINDOW_HEIGHT as u32);
        assert_eq!(config.mode, GameWindowMode::BorderlessWindowed);
        assert_eq!(config.crash_preset, CrashPreset::BareSurface);
        assert!(!config.debug_tools);
    }
}
