//! TrueType fonts rasterised into a GPU glyph atlas (supports Cyrillic and any
//! other script the font covers).

use glam::{Vec2, Vec4};
use std::collections::HashMap;

/// Handle to a font owned by the [`crate::renderer::Renderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontHandle(pub u32);

/// Placement and atlas location of one glyph, in pixels at the rasterised size.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    /// `(u, v, w, h)` in the atlas.
    pub uv: Vec4,
    /// Bitmap size in pixels.
    pub size: Vec2,
    /// Offset of the bitmap's bottom-left corner from the pen position on the baseline (Y up).
    pub offset: Vec2,
    pub advance: f32,
}

/// CPU result of rasterising a font; uploaded by the renderer.
pub struct FontAtlas {
    pub width: u32,
    pub height: u32,
    /// RGBA, white with glyph coverage in alpha.
    pub rgba: Vec<u8>,
    pub glyphs: HashMap<char, Glyph>,
    /// Pixel size the atlas was rasterised at.
    pub px: f32,
    /// Distance from the top of a line to the baseline.
    pub ascent: f32,
    /// Distance between baselines.
    pub line_height: f32,
}

/// Characters rasterised by default: printable ASCII, Latin-1 and Cyrillic.
pub fn default_charset() -> Vec<char> {
    let ranges = [0x20u32..0x7F, 0xA0..0x100, 0x400..0x460, 0x2010..0x2030, 0x2116..0x2117];
    ranges.into_iter().flatten().filter_map(char::from_u32).collect()
}

/// Rasterise `chars` from a TTF/OTF file at `px` pixels per em.
pub fn build_atlas(ttf: &[u8], px: f32, chars: &[char]) -> Result<FontAtlas, &'static str> {
    let font = fontdue::Font::from_bytes(ttf, fontdue::FontSettings::default())?;
    let lm = font.horizontal_line_metrics(px).ok_or("font has no horizontal metrics")?;

    const W: u32 = 1024;
    const PAD: u32 = 1;
    let rasters: Vec<_> = chars
        .iter()
        .filter(|&&c| font.lookup_glyph_index(c) != 0 || c == ' ')
        .map(|&c| (c, font.rasterize(c, px)))
        .collect();

    // Simple shelf packing.
    let (mut x, mut y, mut row_h) = (PAD, PAD, 0u32);
    let mut placed = Vec::with_capacity(rasters.len());
    for (_, (m, _)) in &rasters {
        let (w, h) = (m.width as u32, m.height as u32);
        if x + w + PAD > W {
            x = PAD;
            y += row_h + PAD;
            row_h = 0;
        }
        placed.push((x, y));
        x += w + PAD;
        row_h = row_h.max(h);
    }
    let height = (y + row_h + PAD).next_power_of_two().max(2);
    let mut rgba = vec![0u8; (W * height * 4) as usize];
    let mut glyphs = HashMap::new();
    for ((c, (m, bitmap)), (gx, gy)) in rasters.into_iter().zip(placed) {
        for row in 0..m.height {
            for col in 0..m.width {
                let a = bitmap[row * m.width + col];
                let i = (((gy + row as u32) * W + gx + col as u32) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
            }
        }
        glyphs.insert(
            c,
            Glyph {
                uv: Vec4::new(
                    gx as f32 / W as f32,
                    gy as f32 / height as f32,
                    m.width as f32 / W as f32,
                    m.height as f32 / height as f32,
                ),
                size: Vec2::new(m.width as f32, m.height as f32),
                offset: Vec2::new(m.xmin as f32, m.ymin as f32),
                advance: m.advance_width,
            },
        );
    }
    Ok(FontAtlas { width: W, height, rgba, glyphs, px, ascent: lm.ascent, line_height: lm.new_line_size })
}

/// Size of `content` laid out at `size` pixels per em (width of the widest line, total height).
pub fn measure(atlas: &FontAtlas, content: &str, size: f32) -> Vec2 {
    let s = size / atlas.px;
    let mut widest = 0.0f32;
    let mut lines = 0u32;
    for line in content.split('\n') {
        lines += 1;
        let w: f32 = line.chars().filter_map(|c| atlas.glyphs.get(&c).or_else(|| atlas.glyphs.get(&'?'))).map(|g| g.advance).sum();
        widest = widest.max(w * s);
    }
    Vec2::new(widest, lines as f32 * atlas.line_height * s)
}

/// One positioned glyph: centre (relative to the top-left anchor, Y up),
/// size in output units and UV rect.
pub struct PlacedGlyph {
    pub center: Vec2,
    pub size: Vec2,
    pub uv: Vec4,
}

/// Lay out `content` with a rasterised font at `size` output pixels per em.
pub fn layout(atlas: &FontAtlas, content: &str, size: f32) -> Vec<PlacedGlyph> {
    let s = size / atlas.px;
    let mut out = Vec::with_capacity(content.len());
    let (mut pen, mut line) = (0.0f32, 0u32);
    for ch in content.chars() {
        if ch == '\n' {
            pen = 0.0;
            line += 1;
            continue;
        }
        let Some(g) = atlas.glyphs.get(&ch).or_else(|| atlas.glyphs.get(&'?')) else { continue };
        if g.size.x > 0.0 && g.size.y > 0.0 {
            let baseline_y = -(atlas.ascent + line as f32 * atlas.line_height) * s;
            let center = Vec2::new(pen + (g.offset.x + g.size.x * 0.5) * s, baseline_y + (g.offset.y + g.size.y * 0.5) * s);
            out.push(PlacedGlyph { center, size: g.size * s, uv: g.uv });
        }
        pen += g.advance * s;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTF: &[u8] = include_bytes!("../examples/assets/FiraSans-Regular.ttf");

    #[test]
    fn atlas_covers_cyrillic_and_ascii() {
        let a = build_atlas(TTF, 32.0, &default_charset()).unwrap();
        for c in ['A', 'z', 'Ж', 'я', 'Ё', '5'] {
            assert!(a.glyphs.contains_key(&c), "missing {c}");
        }
        let zh = a.glyphs[&'Ж'];
        assert!(zh.size.x > 4.0 && zh.size.y > 4.0);
        // the glyph bitmap must actually contain ink
        let (gx, gy) = ((zh.uv.x * a.width as f32) as u32, (zh.uv.y * a.height as f32) as u32);
        let ink = (0..zh.size.y as u32)
            .flat_map(|y| (0..zh.size.x as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| a.rgba[(((gy + y) * a.width + gx + x) * 4 + 3) as usize] > 0)
            .count();
        assert!(ink > 20);
    }

    #[test]
    fn glyph_rects_do_not_overlap() {
        let a = build_atlas(TTF, 24.0, &default_charset()).unwrap();
        let rects: Vec<_> = a
            .glyphs
            .values()
            .filter(|g| g.size.x > 0.0)
            .map(|g| (g.uv.x * a.width as f32, g.uv.y * a.height as f32, g.size.x, g.size.y))
            .collect();
        for (i, r) in rects.iter().enumerate() {
            assert!(r.0 + r.2 <= a.width as f32 + 0.01 && r.1 + r.3 <= a.height as f32 + 0.01);
            for q in &rects[i + 1..] {
                let apart = r.0 + r.2 <= q.0 + 0.01 || q.0 + q.2 <= r.0 + 0.01 || r.1 + r.3 <= q.1 + 0.01 || q.1 + q.3 <= r.1 + 0.01;
                assert!(apart, "overlap {r:?} {q:?}");
            }
        }
    }

    #[test]
    fn measure_grows_with_text_and_lines() {
        let a = build_atlas(TTF, 32.0, &default_charset()).unwrap();
        let one = measure(&a, "Привет", 32.0);
        let longer = measure(&a, "Привет, мир", 32.0);
        let two = measure(&a, "Привет\nмир", 32.0);
        assert!(longer.x > one.x);
        assert!((two.y - 2.0 * one.y).abs() < 1e-3);
        assert_eq!(measure(&a, "Привет", 64.0).x, one.x * 2.0);
    }

    #[test]
    fn layout_advances_left_to_right_and_wraps() {
        let a = build_atlas(TTF, 32.0, &default_charset()).unwrap();
        let g = layout(&a, "ДА\nB", 32.0);
        assert_eq!(g.len(), 3);
        assert!(g[1].center.x > g[0].center.x);
        assert!(g[2].center.y < g[0].center.y); // second line is lower
        // glyphs hang below the top anchor
        assert!(g.iter().all(|p| p.center.y < 0.0));
    }
}
