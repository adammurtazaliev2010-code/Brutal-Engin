//! Sprite-sheet animation.

use crate::components::Sprite;
use hecs::World;

/// Plays frames from a uniform sprite sheet on the entity's [`Sprite`].
#[derive(Debug, Clone)]
pub struct SpriteAnimation {
    pub cols: u32,
    pub rows: u32,
    /// Index of the first frame (row-major).
    pub first: u32,
    /// Number of frames in this clip.
    pub frames: u32,
    pub fps: f32,
    pub looping: bool,
    pub playing: bool,
    /// Seconds since the clip started.
    pub time: f32,
}

impl SpriteAnimation {
    pub fn new(cols: u32, rows: u32, first: u32, frames: u32, fps: f32) -> Self {
        Self { cols, rows, first, frames, fps, looping: true, playing: true, time: 0.0 }
    }
    pub fn once(mut self) -> Self {
        self.looping = false;
        self
    }
    /// Switch to another clip, restarting only if it differs from the current one.
    pub fn play(&mut self, first: u32, frames: u32, fps: f32) {
        if (self.first, self.frames) != (first, frames) {
            self.first = first;
            self.frames = frames;
            self.time = 0.0;
        }
        self.fps = fps;
        self.playing = true;
    }
    /// Index within the sheet of the frame to show now.
    pub fn current_frame(&self) -> u32 {
        let n = self.frames.max(1);
        let step = (self.time * self.fps).floor().max(0.0) as u32;
        let i = if self.looping { step % n } else { step.min(n - 1) };
        self.first + i
    }
}

/// Advance all animations by `dt` seconds and update their sprites' UV rects.
pub fn animate_sprites(world: &mut World, dt: f32) {
    for (_, (anim, sprite)) in world.query_mut::<(&mut SpriteAnimation, &mut Sprite)>() {
        if anim.playing {
            anim.time += dt;
            if !anim.looping && anim.time * anim.fps >= anim.frames as f32 {
                anim.playing = false;
            }
        }
        let idx = anim.current_frame();
        let (w, h) = (1.0 / anim.cols.max(1) as f32, 1.0 / anim.rows.max(1) as f32);
        let (u, v) = ((idx % anim.cols.max(1)) as f32 * w, (idx / anim.cols.max(1)) as f32 * h);
        // Keep a horizontal flip that the game may have applied.
        sprite.uv_rect = if sprite.uv_rect.z < 0.0 {
            glam::Vec4::new(u + w, v, -w, h)
        } else {
            glam::Vec4::new(u, v, w, h)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::TextureHandle;
    use glam::{Vec2, Vec4};

    #[test]
    fn loops_through_frames() {
        let mut a = SpriteAnimation::new(4, 1, 0, 4, 10.0);
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(a.current_frame());
            a.time += 0.1;
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 0]);
    }

    #[test]
    fn one_shot_stops_on_last_frame() {
        let mut w = World::new();
        let e = w.spawn((Sprite::new(TextureHandle(0), Vec2::ONE), SpriteAnimation::new(4, 1, 0, 4, 10.0).once()));
        for _ in 0..20 {
            animate_sprites(&mut w, 0.1);
        }
        let a = w.get::<&SpriteAnimation>(e).unwrap();
        assert!(!a.playing);
        assert_eq!(a.current_frame(), 3);
        assert_eq!(w.get::<&Sprite>(e).unwrap().uv_rect, Vec4::new(0.75, 0.0, 0.25, 1.0));
    }

    #[test]
    fn flip_is_preserved() {
        let mut w = World::new();
        let sprite = Sprite::new(TextureHandle(0), Vec2::ONE).flipped_x();
        let e = w.spawn((sprite, SpriteAnimation::new(2, 1, 1, 1, 1.0)));
        animate_sprites(&mut w, 0.0);
        assert_eq!(w.get::<&Sprite>(e).unwrap().uv_rect, Vec4::new(1.0, 0.0, -0.5, 1.0));
    }
}
