//! Keyboard input mapper translating `unbound-app` key events into [`DioramaInput`].

use unbound_engine::prelude::{AppKey, Modifiers, Vec2};

use crate::contracts::DioramaInput;

/// Pure-CPU keyboard mapper for WASD/Arrows, Space (jump), Enter (confirm), R (reset), Esc (pause).
#[derive(Debug, Default, Clone, Copy)]
pub struct DioramaInputMapper {
    move_left: bool,
    move_right: bool,
    move_up: bool,
    move_down: bool,
    pending_jump: bool,
    pending_confirm: bool,
    pending_reset: bool,
    pending_pause: bool,
}

impl DioramaInputMapper {
    /// Create a fresh input mapper with all keys released.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            move_left: false,
            move_right: false,
            move_up: false,
            move_down: false,
            pending_jump: false,
            pending_confirm: false,
            pending_reset: false,
            pending_pause: false,
        }
    }

    /// Process a keyboard press or release event from `unbound-app`.
    pub fn on_key(&mut self, key: AppKey, pressed: bool, _modifiers: Modifiers) {
        match key {
            AppKey::Left | AppKey::Character('a' | 'A') => self.move_left = pressed,
            AppKey::Right | AppKey::Character('d' | 'D') => self.move_right = pressed,
            AppKey::Up | AppKey::Character('w' | 'W') => self.move_up = pressed,
            AppKey::Down | AppKey::Character('s' | 'S') => self.move_down = pressed,
            AppKey::Space if pressed => self.pending_jump = true,
            AppKey::Enter if pressed => self.pending_confirm = true,
            AppKey::Character('r' | 'R') if pressed => self.pending_reset = true,
            AppKey::Escape if pressed => self.pending_pause = true,
            _ => {}
        }
    }

    /// Clear all held movement keys (e.g. on pause, focus loss, or phase transition).
    pub fn clear_held_keys(&mut self) {
        self.move_left = false;
        self.move_right = false;
        self.move_up = false;
        self.move_down = false;
    }

    /// Sample the current frame input and consume all one-shot edge triggers.
    pub fn sample_and_clear_edges(&mut self) -> DioramaInput {
        let x = (i8::from(self.move_right) - i8::from(self.move_left)) as f32;
        let y = (i8::from(self.move_down) - i8::from(self.move_up)) as f32;
        let move_axis = Vec2::new(x, y).normalize_or_zero();

        let input = DioramaInput {
            move_axis,
            jump_pressed: self.pending_jump,
            confirm_pressed: self.pending_confirm,
            reset_pressed: self.pending_reset,
            pause_pressed: self.pending_pause,
        };
        self.pending_jump = false;
        self.pending_confirm = false;
        self.pending_reset = false;
        self.pending_pause = false;
        input
    }
}
