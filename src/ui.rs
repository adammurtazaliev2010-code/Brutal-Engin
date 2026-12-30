//! Screen-space buttons that work with mouse and touch.
//!
//! Position UI entities in window pixels measured from the top-left corner
//! (their `Transform` is the *centre*). Add [`ScreenSpace`] to make a `Sprite` ignore the camera.

use crate::components::{ScreenSpace, Sprite, Transform};
use crate::engine::Engine;
use crate::font::FontHandle;
use crate::input::Input;
use crate::text::Text;
use glam::{Vec2, Vec4};
use hecs::{Entity, World};

/// A clickable rectangle. Needs `Transform`, `Sprite` and [`ScreenSpace`] on the same entity.
#[derive(Debug, Clone, Copy)]
pub struct Button {
    pub normal: Vec4,
    pub hover: Vec4,
    pub pressed: Vec4,
    pub enabled: bool,
}

impl Default for Button {
    fn default() -> Self {
        Self {
            normal: Vec4::new(0.20, 0.24, 0.32, 0.95),
            hover: Vec4::new(0.28, 0.34, 0.46, 0.95),
            pressed: Vec4::new(0.14, 0.60, 0.50, 1.0),
            enabled: true,
        }
    }
}

fn inside(point: Vec2, center: Vec2, size: Vec2) -> bool {
    let d = (point - center).abs();
    d.x <= size.x * 0.5 && d.y <= size.y * 0.5
}

/// Update button colours and return the buttons that were clicked this frame
/// (reported on press). The engine calls this automatically each frame and
/// stores the result in [`Engine::ui_clicks`].
pub fn update_buttons(world: &mut World, input: &Input) -> Vec<Entity> {
    let pointer = input.pointer();
    let pressed_now = input.pointer_pressed();
    let down = input.pointer_down();
    let mut clicked = Vec::new();
    for (e, (t, sprite, button, _)) in world.query_mut::<(&Transform, &mut Sprite, &Button, &ScreenSpace)>() {
        let size = sprite.size * t.scale.truncate().abs();
        let over = button.enabled && inside(pointer, t.xy(), size);
        sprite.color = match (over, down) {
            _ if !button.enabled => button.normal * Vec4::new(0.6, 0.6, 0.6, 1.0),
            (true, true) => button.pressed,
            (true, false) => button.hover,
            _ => button.normal,
        };
        if over && pressed_now {
            clicked.push(e);
        }
    }
    clicked
}

/// Spawn a labelled button centred at `center` (window pixels from the top-left). Returns the button entity.
/// Use `engine.ui_clicks.contains(&button)` in `update` to react to clicks.
pub fn spawn_button(engine: &mut Engine, label: &str, center: Vec2, size: Vec2, font: Option<FontHandle>, text_size: f32) -> Entity {
    let white = engine.renderer.white;
    let button = engine.world.spawn((
        Transform::from_xyz(center.x, center.y, 0.0),
        Sprite::new(white, size),
        Button::default(),
        ScreenSpace,
    ));
    let mut text = Text::hud(label, text_size);
    text.font = font;
    let measured = engine.renderer.measure_text(&text);
    let top_left = center - measured * 0.5;
    engine.world.spawn((Transform::from_xyz(top_left.x, top_left.y, 1.0), text));
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::MouseButton;
    use crate::renderer::TextureHandle;

    fn world_with_button() -> (World, Entity) {
        let mut w = World::new();
        let e = w.spawn((
            Transform::from_xy(100.0, 50.0),
            Sprite::new(TextureHandle(0), Vec2::new(80.0, 40.0)),
            Button::default(),
            ScreenSpace,
        ));
        (w, e)
    }

    #[test]
    fn click_inside_is_reported_outside_is_not() {
        let (mut w, b) = world_with_button();
        let mut input = Input::default();
        input.set_mouse_pos(Vec2::new(130.0, 60.0));
        input.set_button(MouseButton::Left, true);
        assert_eq!(update_buttons(&mut w, &input), vec![b]);

        let mut input = Input::default();
        input.set_mouse_pos(Vec2::new(300.0, 60.0));
        input.set_button(MouseButton::Left, true);
        assert!(update_buttons(&mut w, &input).is_empty());
    }

    #[test]
    fn touch_clicks_and_colours_follow_state() {
        let (mut w, b) = world_with_button();
        let mut input = Input::default();
        update_buttons(&mut w, &input);
        let normal = w.get::<&Sprite>(b).unwrap().color;
        assert_eq!(normal, Button::default().normal);

        input.set_mouse_pos(Vec2::new(100.0, 50.0));
        update_buttons(&mut w, &input);
        assert_eq!(w.get::<&Sprite>(b).unwrap().color, Button::default().hover);

        let mut input = Input::default();
        input.touch_down(1, Vec2::new(100.0, 50.0));
        assert_eq!(update_buttons(&mut w, &input), vec![b]);
        assert_eq!(w.get::<&Sprite>(b).unwrap().color, Button::default().pressed);
    }

    #[test]
    fn disabled_button_ignores_clicks() {
        let (mut w, b) = world_with_button();
        w.get::<&mut Button>(b).unwrap().enabled = false;
        let mut input = Input::default();
        input.set_mouse_pos(Vec2::new(100.0, 50.0));
        input.set_button(MouseButton::Left, true);
        assert!(update_buttons(&mut w, &input).is_empty());
    }
}
