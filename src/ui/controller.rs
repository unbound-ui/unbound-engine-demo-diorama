use unbound_3d_ui::ViewportId;
use unbound_i18n::Locale;

use crate::contracts::{DioramaInput, GamePhase, HudSnapshot, UiAction};
use crate::ui::i18n::LocalePreference;
use crate::ui::overlay::resolve_widget_action;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiScreen {
    #[default]
    TitleMenu,
    ActiveHud,
    PauseMenu,
    VictorySummary,
}

impl UiScreen {
    #[must_use]
    pub const fn from_phase(phase: GamePhase) -> Self {
        match phase {
            GamePhase::Title => Self::TitleMenu,
            GamePhase::Playing => Self::ActiveHud,
            GamePhase::Paused => Self::PauseMenu,
            GamePhase::Victory => Self::VictorySummary,
        }
    }
}

#[derive(Debug)]
pub struct DioramaUiController {
    viewport_id: ViewportId,
    screen: UiScreen,
    locale_preference: LocalePreference,
    active_locale: Locale,
    master_volume: f32,
    muted: bool,
    pending_actions: Vec<UiAction>,
}

impl Default for DioramaUiController {
    fn default() -> Self {
        Self::new(ViewportId::new(1))
    }
}

impl DioramaUiController {
    #[must_use]
    pub fn new(viewport_id: ViewportId) -> Self {
        Self::with_locale_preference(viewport_id, LocalePreference::Auto)
    }

    #[must_use]
    pub fn with_locale_preference(viewport_id: ViewportId, preference: LocalePreference) -> Self {
        let active_locale = preference.apply_global();
        Self {
            viewport_id,
            screen: UiScreen::TitleMenu,
            locale_preference: preference,
            active_locale,
            master_volume: 0.8,
            muted: false,
            pending_actions: Vec::new(),
        }
    }

    #[must_use]
    pub const fn viewport_id(&self) -> ViewportId {
        self.viewport_id
    }

    #[must_use]
    pub const fn active_screen(&self) -> UiScreen {
        self.screen
    }

    #[must_use]
    pub const fn locale_preference(&self) -> LocalePreference {
        self.locale_preference
    }

    #[must_use]
    pub const fn active_locale(&self) -> Locale {
        self.active_locale
    }

    pub fn cycle_locale_preference(&mut self) -> (LocalePreference, Locale) {
        let next_pref = self.locale_preference.next();
        self.locale_preference = next_pref;
        self.active_locale = next_pref.apply_global();
        (next_pref, self.active_locale)
    }

    #[must_use]
    pub const fn master_volume(&self) -> f32 {
        self.master_volume
    }

    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn sync_hud(&mut self, hud: &HudSnapshot) {
        self.screen = UiScreen::from_phase(hud.phase);
    }

    pub fn enqueue_action(&mut self, action: UiAction) {
        match action {
            UiAction::SetMasterVolume(v) if v.is_finite() => {
                self.master_volume = v.clamp(0.0, 1.0);
            }
            UiAction::ToggleMute => {
                self.muted = !self.muted;
            }
            _ => {}
        }
        self.pending_actions.push(action);
    }

    pub fn on_widget_click(&mut self, widget_key: u64) -> Option<UiAction> {
        let action = resolve_widget_action(widget_key)?;
        self.enqueue_action(action);
        Some(action)
    }

    pub fn handle_input_edges(&mut self, input: &DioramaInput) {
        match self.screen {
            UiScreen::TitleMenu if input.confirm_pressed || input.jump_pressed => {
                self.enqueue_action(UiAction::StartGame);
            }
            UiScreen::ActiveHud => {
                if input.pause_pressed {
                    self.enqueue_action(UiAction::PauseGame);
                } else if input.reset_pressed {
                    self.enqueue_action(UiAction::ResetLevel);
                }
            }
            UiScreen::PauseMenu => {
                if input.pause_pressed {
                    self.enqueue_action(UiAction::ResumeGame);
                } else if input.reset_pressed {
                    self.enqueue_action(UiAction::ResetLevel);
                }
            }
            UiScreen::VictorySummary if input.confirm_pressed || input.reset_pressed => {
                self.enqueue_action(UiAction::ResetLevel);
            }
            _ => {}
        }
    }

    pub fn drain_actions(&mut self) -> Vec<UiAction> {
        let mut out = Vec::with_capacity(self.pending_actions.len());
        out.append(&mut self.pending_actions);
        out
    }
}
