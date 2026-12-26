//! `diorama-demo` playable 3D game executable entry point.

use std::path::PathBuf;

use diorama_demo::ui::{DioramaStrings, load_default_locale_preference};
use diorama_demo::{DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, DioramaApp};
use unbound_engine::prelude::{
    CrashPreset, CrashRuntime, GameWindowConfig, GameWindowMode, run_game,
};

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

fn main() {
    let crash_dir = default_crash_dir();
    let _ = std::fs::create_dir_all(&crash_dir);
    let _crash_runtime = CrashRuntime::builder("diorama-demo", crash_dir)
        .app_version(env!("CARGO_PKG_VERSION"))
        .preset(CrashPreset::BareSurface)
        .issue_url("https://github.com/unbound-ui/unbound-engine-demo-diorama/issues/new")
        .install();

    let locale_pref = load_default_locale_preference();
    let active_locale = locale_pref.apply_global();
    let strings = DioramaStrings::for_locale(active_locale);
    let config = build_game_window_config(strings.window_title);
    let app = DioramaApp::default().with_locale_preference(locale_pref);
    if let Err(err) = run_game(app, config) {
        eprintln!("Failed to launch Unbound Diorama: {err}");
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
