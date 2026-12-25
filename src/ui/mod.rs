//! Declarative multilingual UI overlay, input mapper, and screen controller.

pub mod controller;
pub mod i18n;
pub mod input;
pub mod overlay;

pub use controller::{DioramaUiController, UiScreen};
pub use i18n::{
    DioramaStrings, LocalePreference, load_default_locale_preference,
    locale_preference_display_label, save_default_locale_preference,
};
pub use input::DioramaInputMapper;
pub use overlay::{DioramaOverlayBuilder, format_mm_ss, resolve_widget_action, widget_keys};
