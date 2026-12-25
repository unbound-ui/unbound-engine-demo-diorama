//! 7-locale static string catalog and language display helper for the diorama demo.

use unbound_i18n::Locale;

pub use unbound_engine::ui::{
    LocalePreference, load_default_locale_preference, save_default_locale_preference,
};

include!(concat!(env!("OUT_DIR"), "/diorama_strings.rs"));

/// Format the display label for the current locale preference.
#[must_use]
pub fn locale_preference_display_label(
    preference: LocalePreference,
    active_locale: Locale,
) -> String {
    let strings = DioramaStrings::for_locale(active_locale);
    match preference {
        LocalePreference::Auto => {
            strings.fmt_language_auto_resolved(strings.language_auto, active_locale.native_name())
        }
        LocalePreference::Fixed(locale) => String::from(locale.native_name()),
    }
}
