//! Declarative `unbound-app` HUD, title, pause, and victory overlays.

use unbound_app::prelude::{
    Align, BadgeDesc, BadgeVariant, ButtonDesc, ButtonSize, ButtonVariant, Dim, DividerDesc,
    Justify, NodeFlags, ProgressDesc, RawNodeDesc, Rect, Token,
};
use unbound_app::{Edges, ViewBuilder};

use crate::contracts::{HudSnapshot, UiAction};
use crate::ui::controller::{DioramaUiController, UiScreen};
use crate::ui::i18n::{DioramaStrings, locale_preference_display_label};

/// Stable widget keys for clickable buttons and overlay containers.
pub mod widget_keys {
    /// Title screen: start game button.
    pub const BTN_START_GAME: u64 = 0x4449_4F52_0001;
    /// Pause menu: resume button.
    pub const BTN_RESUME_GAME: u64 = 0x4449_4F52_0002;
    /// HUD / Pause / Victory: reset puzzle button.
    pub const BTN_RESET_LEVEL: u64 = 0x4449_4F52_0003;
    /// Pause / Victory: return to title button.
    pub const BTN_RETURN_TITLE: u64 = 0x4449_4F52_0004;
    /// Pause menu: mute toggle button.
    pub const BTN_TOGGLE_MUTE: u64 = 0x4449_4F52_0005;
    /// Pause menu: quit application button.
    pub const BTN_QUIT_APP: u64 = 0x4449_4F52_0006;
    /// In-game HUD: pause button.
    pub const BTN_HUD_PAUSE: u64 = 0x4449_4F52_0007;
    /// Title / Pause: cycle language button.
    pub const BTN_CYCLE_LANGUAGE: u64 = 0x4449_4F52_0008;

    /// Base key for non-interactive layout nodes.
    pub const LAYOUT_BASE: u64 = 0x4449_4F52_1000;
}

/// Resolve a stable widget key into its corresponding [`UiAction`].
#[must_use]
pub const fn resolve_widget_action(widget_key: u64) -> Option<UiAction> {
    match widget_key {
        widget_keys::BTN_START_GAME => Some(UiAction::StartGame),
        widget_keys::BTN_RESUME_GAME => Some(UiAction::ResumeGame),
        widget_keys::BTN_RESET_LEVEL => Some(UiAction::ResetLevel),
        widget_keys::BTN_RETURN_TITLE => Some(UiAction::ReturnToTitle),
        widget_keys::BTN_TOGGLE_MUTE => Some(UiAction::ToggleMute),
        widget_keys::BTN_QUIT_APP => Some(UiAction::QuitApp),
        widget_keys::BTN_HUD_PAUSE => Some(UiAction::PauseGame),
        _ => None,
    }
}

/// Format elapsed seconds as `MM:SS`.
#[must_use]
pub fn format_mm_ss(secs: f32) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.floor() as u64
    } else {
        0
    };
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins:02}:{rem:02}")
}

/// Declarative overlay builder for the diorama demo.
#[derive(Debug, Default, Clone, Copy)]
pub struct DioramaOverlayBuilder;

impl DioramaOverlayBuilder {
    /// Create a new overlay builder.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Build the active screen overlay into `view`.
    pub fn build_for_controller(
        &self,
        controller: &DioramaUiController,
        hud: &HudSnapshot,
        view: &mut ViewBuilder<'_>,
    ) {
        match controller.active_screen() {
            UiScreen::TitleMenu => build_title_menu(controller, view),
            UiScreen::ActiveHud => build_active_hud(controller, hud, view),
            UiScreen::PauseMenu => build_pause_menu(controller, view),
            UiScreen::VictorySummary => build_victory_screen(controller, hud, view),
        }
    }
}

fn centered_modal_shell(
    view: &mut ViewBuilder<'_>,
    root_key: u64,
    card_width: f32,
    build_body: impl FnOnce(&mut ViewBuilder<'_>),
) {
    let shell_desc = RawNodeDesc::container()
        .column()
        .width(Dim::percent(100.0))
        .height(Dim::percent(100.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .padding(Edges::all(24.0))
        .fill_rgba([10, 14, 22, 182]);

    view.container(root_key, shell_desc, |v| {
        let card_desc = RawNodeDesc::container()
            .column()
            .width(Dim::px(card_width))
            .padding(Edges::all(24.0))
            .gap(14.0)
            .radius(8.0)
            .fill_token(u32::from(Token::CARD_BG.raw()))
            .border(u32::from(Token::CARD_BORDER.raw()), 1.0);
        v.container(root_key + 1, card_desc, build_body);
    });
}

fn build_title_menu(controller: &DioramaUiController, view: &mut ViewBuilder<'_>) {
    let base = widget_keys::LAYOUT_BASE + 100;
    let s = DioramaStrings::for_locale(controller.active_locale());
    let lang_current =
        locale_preference_display_label(controller.locale_preference(), controller.active_locale());
    let lang_btn_text = s.fmt_btn_cycle_language(s.language_label, lang_current.as_str());

    let controls = [
        (s.ctrl_move_keys, s.ctrl_move_action),
        (s.ctrl_jump_keys, s.ctrl_jump_action),
        (s.ctrl_reset_keys, s.ctrl_reset_action),
        (s.ctrl_pause_keys, s.ctrl_pause_action),
    ];
    let mechanics = [s.mechanic_1, s.mechanic_2, s.mechanic_3];

    centered_modal_shell(view, base, 580.0, |v| {
        v.text_accent(base + 10, s.title_heading, 26.0, 700);
        v.text_muted(base + 11, s.title_subtitle, 14.0);
        v.divider(base + 12, DividerDesc::horizontal(Rect::ZERO));

        v.text_primary(base + 20, s.section_controls, 15.0, 600);
        v.column(base + 21, |col| {
            for (idx, (keys, action)) in controls.iter().enumerate() {
                let row_key = base + 30 + (idx as u64) * 4;
                col.row_between(row_key, |row| {
                    row.badge(
                        row_key + 1,
                        BadgeDesc::tag(*keys).variant(BadgeVariant::Primary),
                    );
                    row.text_muted(row_key + 2, *action, 13.0);
                });
            }
        });

        v.divider(base + 60, DividerDesc::horizontal(Rect::ZERO));
        v.text_primary(base + 61, s.section_mechanics, 15.0, 600);
        v.column(base + 62, |col| {
            for (idx, line) in mechanics.iter().enumerate() {
                col.text_muted(base + 70 + idx as u64, format!("- {line}"), 13.0);
            }
        });

        v.divider(base + 90, DividerDesc::horizontal(Rect::ZERO));
        v.row_center(base + 91, 12.0, |row| {
            let start_btn = ButtonDesc::new(Rect::ZERO, s.btn_start)
                .with_variant(ButtonVariant::Primary)
                .with_size(ButtonSize::Lg);
            row.button_action(widget_keys::BTN_START_GAME, start_btn, UiAction::StartGame);

            let lang_btn = ButtonDesc::new(Rect::ZERO, lang_btn_text.as_str())
                .with_variant(ButtonVariant::Secondary)
                .with_size(ButtonSize::Md);
            row.button(widget_keys::BTN_CYCLE_LANGUAGE, lang_btn);
        });
    });
}

fn build_active_hud(
    controller: &DioramaUiController,
    hud: &HudSnapshot,
    view: &mut ViewBuilder<'_>,
) {
    let base = widget_keys::LAYOUT_BASE + 300;
    let s = DioramaStrings::for_locale(controller.active_locale());

    let root_desc = RawNodeDesc::container()
        .column()
        .width(Dim::percent(100.0))
        .height(Dim::percent(100.0))
        .padding(Edges::all(16.0))
        .gap(12.0)
        .flags(NodeFlags::POINTER_THROUGH);

    view.container(base, root_desc, |v| {
        v.row_between(base + 1, |top| {
            // Left card: objective, pressure plate & gate status, relic counter.
            let left_desc = RawNodeDesc::container()
                .column()
                .width(Dim::px(380.0))
                .padding(Edges::all(12.0))
                .gap(8.0)
                .radius(6.0)
                .fill_token(u32::from(Token::CARD_BG.raw()))
                .border(u32::from(Token::CARD_BORDER.raw()), 1.0)
                .flags(NodeFlags::POINTER_THROUGH);

            top.container(base + 10, left_desc, |obj| {
                let objective_text = if hud.gate_opened {
                    s.hud_objective_goal
                } else {
                    s.hud_objective_plate
                };
                obj.text_primary(base + 11, objective_text, 13.0, 600);

                obj.row_wrap(base + 12, 8.0, |badges| {
                    let plate_status = if hud.plate_activated {
                        s.hud_plate_active
                    } else {
                        s.hud_plate_inactive
                    };
                    let plate_var = if hud.plate_activated {
                        BadgeVariant::Success
                    } else {
                        BadgeVariant::Warning
                    };
                    badges.badge(
                        base + 13,
                        BadgeDesc::tag(format!("{}: {}", s.hud_plate_label, plate_status))
                            .variant(plate_var),
                    );

                    let gate_status = if hud.gate_opened {
                        s.hud_gate_open
                    } else {
                        s.hud_gate_locked
                    };
                    let gate_var = if hud.gate_opened {
                        BadgeVariant::Success
                    } else {
                        BadgeVariant::Error
                    };
                    badges.badge(
                        base + 14,
                        BadgeDesc::tag(format!("{}: {}", s.hud_gate_label, gate_status))
                            .variant(gate_var),
                    );

                    let relic_text = s.fmt_hud_relic_badge(hud.relics_collected, hud.total_relics);
                    let relic_var = if hud.relics_collected >= hud.total_relics {
                        BadgeVariant::Primary
                    } else {
                        BadgeVariant::Neutral
                    };
                    badges.badge(
                        base + 15,
                        BadgeDesc::tag(relic_text.as_str()).variant(relic_var),
                    );
                });

                obj.progress(
                    base + 16,
                    ProgressDesc::new(Rect::new(0.0, 0.0, 352.0, 6.0))
                        .value(hud.gate_open_ratio)
                        .with_label(s.hud_gate_label),
                );
            });

            // Right card: coordinates, elapsed time, reset & pause buttons.
            let right_desc = RawNodeDesc::container()
                .column()
                .width(Dim::px(250.0))
                .padding(Edges::all(12.0))
                .gap(6.0)
                .radius(6.0)
                .fill_token(u32::from(Token::CARD_BG.raw()))
                .border(u32::from(Token::CARD_BORDER.raw()), 1.0);

            top.container(base + 30, right_desc, |stats| {
                let time_str = format_mm_ss(hud.elapsed_secs);
                stats.text_accent(base + 31, s.fmt_hud_time(time_str.as_str()), 16.0, 700);
                let coords = s.fmt_hud_coords(
                    format!("{:.1}", hud.hero_pos.x),
                    format!("{:.1}", hud.hero_pos.y),
                    format!("{:.1}", hud.hero_pos.z),
                );
                stats.text_muted(base + 32, coords.as_str(), 12.0);
                stats.row_between(base + 33, |btns| {
                    let reset_btn = ButtonDesc::new(Rect::ZERO, s.btn_hud_reset)
                        .with_variant(ButtonVariant::Secondary)
                        .with_size(ButtonSize::Sm);
                    btns.button_action(
                        widget_keys::BTN_RESET_LEVEL,
                        reset_btn,
                        UiAction::ResetLevel,
                    );

                    let pause_btn = ButtonDesc::new(Rect::ZERO, s.btn_hud_pause)
                        .with_variant(ButtonVariant::Secondary)
                        .with_size(ButtonSize::Sm);
                    btns.button_action(widget_keys::BTN_HUD_PAUSE, pause_btn, UiAction::PauseGame);
                });
            });
        });

        v.spacer(base + 60);

        // Bottom compact controls hint bar.
        let bar_shell = RawNodeDesc::container()
            .row()
            .width(Dim::percent(100.0))
            .justify(Justify::Center)
            .flags(NodeFlags::POINTER_THROUGH);
        v.container(base + 70, bar_shell, |center| {
            let pill = RawNodeDesc::container()
                .row()
                .padding(Edges::xy(16.0, 8.0))
                .radius(6.0)
                .fill_token(u32::from(Token::CARD_BG.raw()))
                .border(u32::from(Token::CARD_BORDER.raw()), 1.0)
                .flags(NodeFlags::POINTER_THROUGH);
            center.container(base + 71, pill, |row| {
                row.text_muted(base + 72, s.hud_controls_bar, 12.0);
            });
        });
    });
}

fn build_pause_menu(controller: &DioramaUiController, view: &mut ViewBuilder<'_>) {
    let base = widget_keys::LAYOUT_BASE + 500;
    let s = DioramaStrings::for_locale(controller.active_locale());
    let mute_label = if controller.is_muted() {
        s.btn_mute_on
    } else {
        s.btn_mute_off
    };
    let lang_current =
        locale_preference_display_label(controller.locale_preference(), controller.active_locale());
    let lang_btn_text = s.fmt_btn_cycle_language(s.language_label, lang_current.as_str());

    centered_modal_shell(view, base, 420.0, |v| {
        v.text_accent(base + 10, s.pause_heading, 24.0, 700);
        v.text_muted(base + 11, s.pause_subtitle, 13.0);
        v.divider(base + 12, DividerDesc::horizontal(Rect::ZERO));

        let resume_btn = ButtonDesc::new(Rect::ZERO, s.btn_resume)
            .with_variant(ButtonVariant::Primary)
            .with_size(ButtonSize::Lg);
        v.button_action(
            widget_keys::BTN_RESUME_GAME,
            resume_btn,
            UiAction::ResumeGame,
        );

        let restart_btn = ButtonDesc::new(Rect::ZERO, s.btn_restart)
            .with_variant(ButtonVariant::Secondary)
            .with_size(ButtonSize::Md);
        v.button_action(
            widget_keys::BTN_RESET_LEVEL,
            restart_btn,
            UiAction::ResetLevel,
        );

        let mute_btn = ButtonDesc::new(Rect::ZERO, mute_label)
            .with_variant(ButtonVariant::Secondary)
            .with_size(ButtonSize::Md);
        v.button_action(widget_keys::BTN_TOGGLE_MUTE, mute_btn, UiAction::ToggleMute);

        let lang_btn = ButtonDesc::new(Rect::ZERO, lang_btn_text.as_str())
            .with_variant(ButtonVariant::Secondary)
            .with_size(ButtonSize::Md);
        v.button(widget_keys::BTN_CYCLE_LANGUAGE, lang_btn);

        let title_btn = ButtonDesc::new(Rect::ZERO, s.btn_return_title)
            .with_variant(ButtonVariant::Secondary)
            .with_size(ButtonSize::Md);
        v.button_action(
            widget_keys::BTN_RETURN_TITLE,
            title_btn,
            UiAction::ReturnToTitle,
        );

        let quit_btn = ButtonDesc::new(Rect::ZERO, s.btn_quit)
            .with_variant(ButtonVariant::Secondary)
            .with_size(ButtonSize::Md);
        v.button_action(widget_keys::BTN_QUIT_APP, quit_btn, UiAction::QuitApp);
    });
}

fn build_victory_screen(
    controller: &DioramaUiController,
    hud: &HudSnapshot,
    view: &mut ViewBuilder<'_>,
) {
    let base = widget_keys::LAYOUT_BASE + 700;
    let s = DioramaStrings::for_locale(controller.active_locale());
    let time_str = format_mm_ss(hud.elapsed_secs);

    centered_modal_shell(view, base, 480.0, |v| {
        v.text_accent(base + 10, s.victory_heading, 26.0, 700);
        v.text_muted(base + 11, s.victory_subtitle, 14.0);
        v.divider(base + 12, DividerDesc::horizontal(Rect::ZERO));

        v.text_primary(
            base + 20,
            s.fmt_victory_time_label(time_str.as_str()),
            15.0,
            600,
        );
        v.text_primary(
            base + 21,
            s.fmt_victory_relic_label(hud.relics_collected, hud.total_relics),
            15.0,
            600,
        );

        v.divider(base + 30, DividerDesc::horizontal(Rect::ZERO));
        v.row_center(base + 31, 12.0, |row| {
            let replay_btn = ButtonDesc::new(Rect::ZERO, s.btn_play_again)
                .with_variant(ButtonVariant::Primary)
                .with_size(ButtonSize::Lg);
            row.button_action(
                widget_keys::BTN_RESET_LEVEL,
                replay_btn,
                UiAction::ResetLevel,
            );

            let title_btn = ButtonDesc::new(Rect::ZERO, s.btn_return_title)
                .with_variant(ButtonVariant::Secondary)
                .with_size(ButtonSize::Md);
            row.button_action(
                widget_keys::BTN_RETURN_TITLE,
                title_btn,
                UiAction::ReturnToTitle,
            );
        });
    });
}
