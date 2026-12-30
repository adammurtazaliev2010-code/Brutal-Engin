//! Bitmap text. Uses a built-in 8x8 pixel font (ASCII only), so no font files are needed.

use font8x8::{UnicodeFonts, BASIC_FONTS};
use glam::{Vec2, Vec4};

/// Atlas layout: 16 columns x 8 rows of 8x8 glyphs, indexed by ASCII code.
pub const ATLAS_COLS: u32 = 16;
pub const ATLAS_ROWS: u32 = 8;
pub const ATLAS_W: u32 = ATLAS_COLS * 8;
pub const ATLAS_H: u32 = ATLAS_ROWS * 8;
/// Distance between lines relative to the glyph size.
pub const LINE_HEIGHT: f32 = 1.25;

/// Text drawn by the sprite renderer.
///
/// With `screen_space == false` the text lives in the world: the entity's
/// `Transform` is the top-left corner and the camera moves/zooms it.
/// With `screen_space == true` it is a HUD: `translation.x/y` are pixels from
/// the top-left corner of the window and the camera is ignored.
#[derive(Debug, Clone)]
pub struct Text {
    pub content: String,
    /// Height (and width) of one character in world units / pixels.
    pub size: f32,
    pub color: Vec4,
    pub screen_space: bool,
    /// TrueType font from [`crate::renderer::Renderer::load_font`]; `None` uses the built-in pixel font.
    pub font: Option<crate::font::FontHandle>,
}

impl Text {
    pub fn new(content: impl Into<String>, size: f32) -> Self {
        Self { content: content.into(), size, color: Vec4::ONE, screen_space: false, font: None }
    }
    /// HUD text positioned in window pixels.
    pub fn hud(content: impl Into<String>, size: f32) -> Self {
        Self { screen_space: true, ..Self::new(content, size) }
    }
    pub fn with_color(mut self, c: Vec4) -> Self {
        self.color = c;
        self
    }
    pub fn with_font(mut self, f: crate::font::FontHandle) -> Self {
        self.font = Some(f);
        self
    }
}

/// RGBA pixels of the glyph atlas (white, alpha = glyph coverage).
pub fn build_atlas() -> Vec<u8> {
    let mut px = vec![0u8; (ATLAS_W * ATLAS_H * 4) as usize];
    for code in 0u32..128 {
        let Some(ch) = char::from_u32(code) else { continue };
        let Some(rows) = BASIC_FONTS.get(ch) else { continue };
        let (gx, gy) = ((code % ATLAS_COLS) * 8, (code / ATLAS_COLS) * 8);
        for (y, row) in rows.iter().enumerate() {
            for x in 0..8u32 {
                if row >> x & 1 == 1 {
                    let i = (((gy + y as u32) * ATLAS_W + gx + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    px
}

/// Size of bitmap-font text: (widest line, total height).
pub fn measure(content: &str, size: f32) -> Vec2 {
    let lines = content.split('\n');
    let n = lines.clone().count() as f32;
    let widest = lines.map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    Vec2::new(widest * size, n * size * LINE_HEIGHT)
}

/// UV rectangle `(u, v, w, h)` of an ASCII glyph in the atlas.
pub fn glyph_uv(code: u32) -> Vec4 {
    let (w, h) = (1.0 / ATLAS_COLS as f32, 1.0 / ATLAS_ROWS as f32);
    Vec4::new((code % ATLAS_COLS) as f32 * w, (code / ATLAS_COLS) as f32 * h, w, h)
}

/// Glyphs of `content`: the centre of each glyph relative to the top-left
/// anchor (Y up) and its UV rect. Spaces and non-ASCII characters are skipped
/// but still advance the cursor. `\n` starts a new line.
pub fn layout(content: &str, size: f32) -> impl Iterator<Item = (Vec2, Vec4)> + '_ {
    let mut col = 0u32;
    let mut line = 0u32;
    content.chars().filter_map(move |ch| {
        if ch == '\n' {
            col = 0;
            line += 1;
            return None;
        }
        let pos = Vec2::new(col as f32 * size + size * 0.5, -(line as f32 * size * LINE_HEIGHT + size * 0.5));
        col += 1;
        let code = ch as u32;
        (code > 32 && code < 128).then(|| (pos, glyph_uv(code)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_has_pixels_for_letters_but_not_space() {
        let px = build_atlas();
        let coverage = |code: u32| {
            let (gx, gy) = ((code % ATLAS_COLS) * 8, (code / ATLAS_COLS) * 8);
            (0..8)
                .flat_map(|y| (0..8).map(move |x| (x, y)))
                .filter(|&(x, y)| px[(((gy + y) * ATLAS_W + gx + x) * 4 + 3) as usize] != 0)
                .count()
        };
        assert!(coverage('A' as u32) > 10);
        assert_eq!(coverage(' ' as u32), 0);
    }

    #[test]
    fn measure_counts_widest_line() {
        assert_eq!(measure("ab\nabcd", 10.0), Vec2::new(40.0, 25.0));
    }

    #[test]
    fn layout_advances_and_wraps() {
        let g: Vec<_> = layout("A B\nC", 10.0).collect();
        assert_eq!(g.len(), 3); // the space is skipped
        assert_eq!(g[0].0, Vec2::new(5.0, -5.0));
        assert_eq!(g[1].0, Vec2::new(25.0, -5.0)); // 'B' is two cells to the right
        assert_eq!(g[2].0, Vec2::new(5.0, -17.5)); // second line
    }

    #[test]
    fn glyph_uv_points_into_atlas() {
        let uv = glyph_uv('A' as u32); // 65 -> col 1, row 4
        assert_eq!(uv, Vec4::new(1.0 / 16.0, 0.5, 1.0 / 16.0, 1.0 / 8.0));
    }
}
