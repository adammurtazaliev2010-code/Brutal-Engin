//! Keyboard, mouse and touch state, polled from game code.

use glam::Vec2;
use std::collections::{HashMap, HashSet};

pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode;

/// Input state for the current frame.
///
/// Positions are in physical pixels, origin at the top-left corner of the window.
#[derive(Debug, Default)]
pub struct Input {
    keys_down: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    keys_released: HashSet<KeyCode>,
    buttons_down: HashSet<MouseButton>,
    buttons_pressed: HashSet<MouseButton>,
    buttons_released: HashSet<MouseButton>,
    mouse_pos: Vec2,
    mouse_delta: Vec2,
    scroll: Vec2,
    touches: HashMap<u64, Vec2>,
    touch_started: Vec<(u64, Vec2)>,
    touch_ended: Vec<u64>,
}

impl Input {
    // ---- keyboard ----
    /// True while the key is held.
    pub fn key_down(&self, key: KeyCode) -> bool {
        self.keys_down.contains(&key)
    }
    /// True only on the frame the key went down.
    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }
    /// True only on the frame the key went up.
    pub fn key_released(&self, key: KeyCode) -> bool {
        self.keys_released.contains(&key)
    }
    /// -1, 0 or +1 depending on which of two keys is held.
    pub fn axis(&self, negative: KeyCode, positive: KeyCode) -> f32 {
        self.key_down(positive) as i32 as f32 - self.key_down(negative) as i32 as f32
    }

    // ---- mouse ----
    pub fn mouse_down(&self, b: MouseButton) -> bool {
        self.buttons_down.contains(&b)
    }
    pub fn mouse_pressed(&self, b: MouseButton) -> bool {
        self.buttons_pressed.contains(&b)
    }
    pub fn mouse_released(&self, b: MouseButton) -> bool {
        self.buttons_released.contains(&b)
    }
    pub fn mouse_pos(&self) -> Vec2 {
        self.mouse_pos
    }
    /// Cursor movement since the previous frame.
    pub fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }
    /// Scroll wheel movement this frame (x, y).
    pub fn scroll(&self) -> Vec2 {
        self.scroll
    }

    // ---- touch ----
    /// All fingers currently touching the screen.
    pub fn touches(&self) -> impl Iterator<Item = (u64, Vec2)> + '_ {
        self.touches.iter().map(|(k, v)| (*k, *v))
    }
    /// Fingers that touched down this frame.
    pub fn touches_started(&self) -> &[(u64, Vec2)] {
        &self.touch_started
    }
    /// Ids of fingers that were lifted this frame.
    pub fn touches_ended(&self) -> &[u64] {
        &self.touch_ended
    }

    // ---- unified pointer (mouse or first finger) ----
    /// Position of the mouse, or of a finger if one is touching. Handy for
    /// games that should work identically on desktop and phones.
    pub fn pointer(&self) -> Vec2 {
        self.touches.values().next().copied().unwrap_or(self.mouse_pos)
    }
    /// True while the left mouse button or any finger is down.
    pub fn pointer_down(&self) -> bool {
        self.mouse_down(MouseButton::Left) || !self.touches.is_empty()
    }
    /// True on the frame the left button or a finger went down.
    pub fn pointer_pressed(&self) -> bool {
        self.mouse_pressed(MouseButton::Left) || !self.touch_started.is_empty()
    }

    // ---- engine-side updates ----
    pub(crate) fn set_key(&mut self, key: KeyCode, down: bool) {
        if down {
            if self.keys_down.insert(key) {
                self.keys_pressed.insert(key);
            }
        } else if self.keys_down.remove(&key) {
            self.keys_released.insert(key);
        }
    }
    pub(crate) fn set_button(&mut self, b: MouseButton, down: bool) {
        if down {
            if self.buttons_down.insert(b) {
                self.buttons_pressed.insert(b);
            }
        } else if self.buttons_down.remove(&b) {
            self.buttons_released.insert(b);
        }
    }
    pub(crate) fn set_mouse_pos(&mut self, p: Vec2) {
        self.mouse_delta += p - self.mouse_pos;
        self.mouse_pos = p;
    }
    pub(crate) fn add_scroll(&mut self, s: Vec2) {
        self.scroll += s;
    }
    pub(crate) fn touch_down(&mut self, id: u64, p: Vec2) {
        self.touches.insert(id, p);
        self.touch_started.push((id, p));
    }
    pub(crate) fn touch_move(&mut self, id: u64, p: Vec2) {
        self.touches.insert(id, p);
    }
    pub(crate) fn touch_up(&mut self, id: u64) {
        if self.touches.remove(&id).is_some() {
            self.touch_ended.push(id);
        }
    }
    /// Clear per-frame edge state. Called by the engine at the end of each frame.
    pub(crate) fn end_frame(&mut self) {
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.buttons_pressed.clear();
        self.buttons_released.clear();
        self.mouse_delta = Vec2::ZERO;
        self.scroll = Vec2::ZERO;
        self.touch_started.clear();
        self.touch_ended.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressed_is_edge_triggered() {
        let mut i = Input::default();
        i.set_key(KeyCode::Space, true);
        assert!(i.key_pressed(KeyCode::Space) && i.key_down(KeyCode::Space));
        i.end_frame();
        assert!(!i.key_pressed(KeyCode::Space) && i.key_down(KeyCode::Space));
        i.set_key(KeyCode::Space, false);
        assert!(i.key_released(KeyCode::Space) && !i.key_down(KeyCode::Space));
    }

    #[test]
    fn axis_combines_keys() {
        let mut i = Input::default();
        assert_eq!(i.axis(KeyCode::KeyA, KeyCode::KeyD), 0.0);
        i.set_key(KeyCode::KeyD, true);
        assert_eq!(i.axis(KeyCode::KeyA, KeyCode::KeyD), 1.0);
        i.set_key(KeyCode::KeyA, true);
        assert_eq!(i.axis(KeyCode::KeyA, KeyCode::KeyD), 0.0);
    }

    #[test]
    fn touch_acts_as_pointer() {
        let mut i = Input::default();
        i.touch_down(7, Vec2::new(10.0, 20.0));
        assert!(i.pointer_pressed() && i.pointer_down());
        assert_eq!(i.pointer(), Vec2::new(10.0, 20.0));
        i.end_frame();
        i.touch_up(7);
        assert!(!i.pointer_down());
        assert_eq!(i.touches_ended(), &[7]);
    }
}
