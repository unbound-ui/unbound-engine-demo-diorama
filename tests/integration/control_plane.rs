use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use diorama_demo::control_plane::{
    CAPABILITY_INPUT_INJECT, CAPABILITY_TIME_MACHINE_BRANCH, CAPABILITY_TIME_MACHINE_SEEK,
    CAPABILITY_TIME_MACHINE_SNAPSHOT, CAPABILITY_TIME_MACHINE_STATUS, CAPABILITY_WORLD_SET_PHASE,
    CAPABILITY_WORLD_STEP_TICKS, CAPABILITY_WORLD_SUMMARY, DIORAMA_APP_NAME,
    DioramaControlPlaneConfig, DioramaControlPlaneHost, FLAG_DEV_CTL,
    FLAG_ENABLE_DEBUG_CAPABILITIES, parse_launch_args, send_local_ipc_http_request,
};
use diorama_demo::{DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, DioramaApp, DioramaConfig};
use serde_json::{Value, json};
use unbound_app::control_plane::ControlPlaneTransport;
use unbound_app::prelude::{AppContext, Application, Vec2};
use unbound_app::{
    CAPABILITY_APP_CAPABILITIES, CAPABILITY_APP_GRACEFUL_EXIT, CAPABILITY_APP_HEALTH,
    CAPABILITY_APP_VERSION,
};
use unbound_mcp::McpCapabilityTier;

struct TestHostPump {
    host: Arc<DioramaControlPlaneHost>,
    stop: Arc<AtomicBool>,
    quit_observed: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestHostPump {
    fn start(debug_capabilities_enabled: bool, tag: &str) -> Self {
        let runtime_dir = std::env::temp_dir().join(format!(
            "diorama-cp-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let cfg = DioramaControlPlaneConfig::default()
            .with_app_name(DIORAMA_APP_NAME)
            .with_transport(ControlPlaneTransport::LocalIpc)
            .with_runtime_dir(runtime_dir)
            .with_headless(true)
            .with_debug_capabilities(debug_capabilities_enabled);
        let host = Arc::new(DioramaControlPlaneHost::start(cfg).expect("start control plane host"));
        let stop = Arc::new(AtomicBool::new(false));
        let quit_observed = Arc::new(AtomicBool::new(false));

        let host_for_thread = Arc::clone(&host);
        let stop_for_thread = Arc::clone(&stop);
        let quit_for_thread = Arc::clone(&quit_observed);
        let handle = thread::spawn(move || {
            let mut app = DioramaApp::new_headless(DioramaConfig::default())
                .with_debug_capabilities(debug_capabilities_enabled);
            let mut ctx = AppContext::new(Vec2::new(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT));
            let mut state = app.init(&mut ctx);
            while !stop_for_thread.load(Ordering::SeqCst) {
                let _ = host_for_thread.poll_and_dispatch(&app, &mut state, &mut ctx);
                if state.quit_requested {
                    quit_for_thread.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(2));
            }
        });

        Self {
            host,
            stop,
            quit_observed,
            handle: Some(handle),
        }
    }

    fn endpoint(&self) -> &str {
        self.host.ipc_endpoint().expect("ipc endpoint")
    }

    fn token(&self) -> Option<&str> {
        self.host.token()
    }

    fn post_ext(&self, method: &str, params: Value) -> (u16, Value) {
        let body = serde_json::to_vec(&json!({
            "method": method,
            "params": params,
        }))
        .expect("serialize ext payload");
        send_local_ipc_http_request(self.endpoint(), "POST", "/ext", self.token(), Some(&body))
            .expect("POST /ext request")
    }

    fn post_mcp(&self, rpc_body: Value) -> (u16, Value) {
        let body = serde_json::to_vec(&rpc_body).expect("serialize mcp payload");
        send_local_ipc_http_request(self.endpoint(), "POST", "/mcp", self.token(), Some(&body))
            .expect("POST /mcp request")
    }

    fn get_commands(&self) -> (u16, Value) {
        send_local_ipc_http_request(self.endpoint(), "GET", "/commands", self.token(), None)
            .expect("GET /commands request")
    }
}

impl Drop for TestHostPump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn mcp_tool_names(list_resp: &Value) -> Vec<String> {
    list_resp["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn mcp_call_tool(pump: &TestHostPump, id: u64, name: &str, arguments: Value) -> Value {
    let (status, resp) = pump.post_mcp(json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments,
        }
    }));
    assert_eq!(status, 200);
    resp
}

#[test]
fn default_mode_exposes_only_readonly_and_lifecycle_capabilities_and_blocks_debug() {
    let launch = parse_launch_args(Vec::<&str>::new());
    assert!(!launch.debug_capabilities_enabled);

    let pump = TestHostPump::start(launch.debug_capabilities_enabled, "default");

    let (cmd_status, cmds) = pump.get_commands();
    assert_eq!(cmd_status, 200);
    let cmd_names: Vec<String> = cmds
        .as_array()
        .expect("commands array")
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();

    for required in [
        CAPABILITY_APP_CAPABILITIES,
        CAPABILITY_APP_VERSION,
        CAPABILITY_APP_HEALTH,
        CAPABILITY_APP_GRACEFUL_EXIT,
    ] {
        assert!(
            cmd_names.iter().any(|n| n == required),
            "default mode must expose `{required}`"
        );
    }

    for forbidden in [
        CAPABILITY_INPUT_INJECT,
        CAPABILITY_WORLD_SUMMARY,
        CAPABILITY_WORLD_STEP_TICKS,
        CAPABILITY_WORLD_SET_PHASE,
        CAPABILITY_TIME_MACHINE_STATUS,
        CAPABILITY_TIME_MACHINE_SNAPSHOT,
        CAPABILITY_TIME_MACHINE_SEEK,
        CAPABILITY_TIME_MACHINE_BRANCH,
    ] {
        assert!(
            !cmd_names.iter().any(|n| n == forbidden),
            "default mode must NOT expose debug capability `{forbidden}`"
        );
        let (status, err_body) = pump.post_ext(forbidden, json!({}));
        assert_ne!(
            status, 200,
            "default mode must reject POST /ext `{forbidden}`: {err_body}"
        );
    }

    let (ver_status, ver_body) = pump.post_ext(CAPABILITY_APP_VERSION, json!({}));
    assert_eq!(ver_status, 200);
    assert_eq!(ver_body["appName"], DIORAMA_APP_NAME);
    assert_eq!(ver_body["appVersion"], env!("CARGO_PKG_VERSION"));

    let (health_status, health_body) = pump.post_ext(CAPABILITY_APP_HEALTH, json!({}));
    assert_eq!(health_status, 200);
    assert_eq!(health_body["status"], "ok");
    assert_eq!(health_body["custom"]["debugCapabilitiesEnabled"], false);

    let (caps_status, caps_body) = pump.post_ext(CAPABILITY_APP_CAPABILITIES, json!({}));
    assert_eq!(caps_status, 200);
    let cap_list = caps_body["capabilities"]
        .as_array()
        .expect("capabilities array");
    assert!(
        !cap_list.iter().any(|c| {
            let name = c.get("name").and_then(Value::as_str).unwrap_or("");
            name.starts_with("input.")
                || name.starts_with("world.")
                || name.starts_with("time_machine.")
        }),
        "app.capabilities must not list debug namespaces in default mode"
    );

    let (mcp_list_status, mcp_list) = pump.post_mcp(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    }));
    assert_eq!(mcp_list_status, 200);
    let tools = mcp_tool_names(&mcp_list);
    assert!(tools.iter().any(|t| t == "app_capabilities"));
    assert!(tools.iter().any(|t| t == "app_version"));
    assert!(tools.iter().any(|t| t == "app_health"));
    assert!(tools.iter().any(|t| t == "app_graceful_exit"));
    assert!(!tools.iter().any(|t| t == "input_inject"));
    assert!(!tools.iter().any(|t| t == "world_summary"));
    assert!(!tools.iter().any(|t| t == "world_step_ticks"));
    assert!(!tools.iter().any(|t| t == "time_machine_seek"));

    let mcp_ver = mcp_call_tool(&pump, 2, "app_version", json!({}));
    assert!(mcp_ver.get("error").is_none());
    assert_eq!(mcp_ver["result"]["isError"], Value::Null);

    let mcp_blocked = mcp_call_tool(&pump, 3, "input_inject", json!({ "moveX": 1.0 }));
    assert!(
        mcp_blocked.get("error").is_some()
            || mcp_blocked["result"]["isError"].as_bool() == Some(true),
        "default mode MCP must reject input_inject: {mcp_blocked}"
    );

    let (exit_status, exit_body) = pump.post_ext(
        CAPABILITY_APP_GRACEFUL_EXIT,
        json!({ "reason": "smoke-test" }),
    );
    assert_eq!(exit_status, 200);
    assert_eq!(exit_body["accepted"], true);
    assert_eq!(exit_body["exiting"], true);
    assert_eq!(exit_body["reason"], "smoke-test");

    thread::sleep(Duration::from_millis(20));
    assert!(pump.quit_observed.load(Ordering::SeqCst));
}

#[test]
fn debug_mode_cli_flags_enable_debug_capabilities_and_enforce_three_tier_mcp_policy() {
    let launch_a = parse_launch_args([FLAG_ENABLE_DEBUG_CAPABILITIES]);
    let launch_b = parse_launch_args([FLAG_DEV_CTL]);
    assert!(launch_a.debug_capabilities_enabled);
    assert!(launch_b.debug_capabilities_enabled);

    let pump = TestHostPump::start(launch_a.debug_capabilities_enabled, "debug");

    let (caps_status, caps_body) = pump.post_ext(CAPABILITY_APP_CAPABILITIES, json!({}));
    assert_eq!(caps_status, 200);
    let cap_list = caps_body["capabilities"]
        .as_array()
        .expect("capabilities array");
    for expected in [
        CAPABILITY_WORLD_SUMMARY,
        CAPABILITY_WORLD_STEP_TICKS,
        CAPABILITY_WORLD_SET_PHASE,
        CAPABILITY_INPUT_INJECT,
        CAPABILITY_TIME_MACHINE_STATUS,
        CAPABILITY_TIME_MACHINE_SNAPSHOT,
        CAPABILITY_TIME_MACHINE_SEEK,
        CAPABILITY_TIME_MACHINE_BRANCH,
    ] {
        assert!(
            cap_list
                .iter()
                .any(|c| c.get("name").and_then(Value::as_str) == Some(expected)),
            "debug mode must register `{expected}`"
        );
    }

    let (mcp_list_status, mcp_list) = pump.post_mcp(json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/list",
        "params": {}
    }));
    assert_eq!(mcp_list_status, 200);
    let tools = mcp_tool_names(&mcp_list);
    for expected_mcp in [
        "app_capabilities",
        "app_version",
        "app_health",
        "app_graceful_exit",
        "world_summary",
        "world_step_ticks",
        "world_set_phase",
        "input_inject",
        "time_machine_status",
        "time_machine_snapshot",
        "time_machine_seek",
        "time_machine_branch",
    ] {
        assert!(
            tools.iter().any(|t| t == expected_mcp),
            "debug mode MCP tools/list must include `{expected_mcp}`"
        );
    }

    let (phase_status, phase_body) =
        pump.post_ext(CAPABILITY_WORLD_SET_PHASE, json!({ "action": "start" }));
    assert_eq!(phase_status, 200);
    assert_eq!(phase_body["world"]["phase"], "playing");

    let (step_status, step_body) =
        pump.post_ext(CAPABILITY_WORLD_STEP_TICKS, json!({ "ticks": 10 }));
    assert_eq!(step_status, 200);
    assert_eq!(step_body["stepsExecuted"], 10);
    assert_eq!(step_body["world"]["simTicks"], 10);

    let (snap_status, snap_body) =
        pump.post_ext(CAPABILITY_TIME_MACHINE_SNAPSHOT, json!({ "label": "t10" }));
    assert_eq!(snap_status, 200);
    let snap_id = snap_body["snapshotId"].as_u64().expect("snapshot id");

    let (inject_status, inject_body) = pump.post_ext(
        CAPABILITY_INPUT_INJECT,
        json!({ "moveX": 1.0, "jump": true }),
    );
    assert_eq!(inject_status, 200);
    assert_eq!(inject_body["world"]["simTicks"], 11);

    let (seek_status, seek_body) = pump.post_ext(
        CAPABILITY_TIME_MACHINE_SEEK,
        json!({ "snapshotId": snap_id }),
    );
    assert_eq!(seek_status, 200);
    assert_eq!(seek_body["rewoundToTick"], 10);

    let (branch_status, branch_body) = pump.post_ext(
        CAPABILITY_TIME_MACHINE_BRANCH,
        json!({ "snapshotId": snap_id, "name": "alt-run" }),
    );
    assert_eq!(branch_status, 200);
    assert_eq!(branch_body["branch"], "alt-run");
    assert_eq!(branch_body["branchTick"], 10);

    pump.host.gateway().mcp_policy().update(|policy| {
        policy.disable_tier(&McpCapabilityTier::Write);
    });

    let (_, list_no_write) = pump.post_mcp(json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/list",
        "params": {}
    }));
    let tools_no_write = mcp_tool_names(&list_no_write);
    assert!(tools_no_write.iter().any(|t| t == "world_summary"));
    assert!(!tools_no_write.iter().any(|t| t == "input_inject"));
    assert!(!tools_no_write.iter().any(|t| t == "world_step_ticks"));

    let call_ro = mcp_call_tool(&pump, 12, "world_summary", json!({}));
    assert!(call_ro.get("error").is_none());

    let call_mut_denied = mcp_call_tool(&pump, 13, "input_inject", json!({ "moveX": 1.0 }));
    assert!(
        call_mut_denied.get("error").is_some(),
        "Write-disabled policy must reject Mutating tool input_inject: {call_mut_denied}"
    );

    pump.host.gateway().mcp_policy().update(|policy| {
        policy.disable_tier(&McpCapabilityTier::Admin);
    });

    let (_, list_no_admin) = pump.post_mcp(json!({
        "jsonrpc": "2.0",
        "id": 14,
        "method": "tools/list",
        "params": {}
    }));
    let tools_no_admin = mcp_tool_names(&list_no_admin);
    assert!(tools_no_admin.iter().any(|t| t == "world_summary"));
    assert!(!tools_no_admin.iter().any(|t| t == "time_machine_seek"));
    assert!(!tools_no_admin.iter().any(|t| t == "time_machine_branch"));
    assert!(!tools_no_admin.iter().any(|t| t == "app_graceful_exit"));

    let call_admin_denied =
        mcp_call_tool(&pump, 15, "time_machine_seek", json!({ "snapshotId": 0 }));
    assert!(
        call_admin_denied.get("error").is_some(),
        "Admin-disabled policy must reject Destructive tool time_machine_seek: {call_admin_denied}"
    );

    pump.host.gateway().mcp_policy().update(|policy| {
        policy.enable_tier(McpCapabilityTier::Write);
        policy.enable_tier(McpCapabilityTier::Admin);
    });

    let mcp_exit = mcp_call_tool(
        &pump,
        16,
        "app_graceful_exit",
        json!({ "reason": "mcp-exit" }),
    );
    assert!(mcp_exit.get("error").is_none());

    thread::sleep(Duration::from_millis(20));
    assert!(pump.quit_observed.load(Ordering::SeqCst));
}
