//! Software rendering into an RGB frame buffer: rectangles, images and text.
//!
//! Everything is drawn into one `Frame`; the platform layer copies it to the screen.

use crate::geom::Rect;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};

pub type Rgb = [u8; 3];
pub const WHITE: Rgb = [255, 255, 255];
pub const BLACK: Rgb = [0, 0, 0];
pub const GREY: Rgb = [100, 100, 100];
pub const LIGHT: Rgb = [215, 215, 215];

pub struct Frame {
    pub w: i32,
    pub h: i32,
    /// RGB, 3 bytes per pixel, rows of `w * 3` bytes
    pub buf: Vec<u8>,
}

impl Frame {
    pub fn new(w: i32, h: i32) -> Frame {
        Frame { w, h, buf: vec![255; (w * h * 3) as usize] }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    pub fn fill(&mut self, r: Rect, c: Rgb) {
        let r = r.intersect(&self.rect());
        for y in r.y..r.bottom() {
            let row = &mut self.buf[((y * self.w + r.x) * 3) as usize..((y * self.w + r.right()) * 3) as usize];
            for px in row.chunks_exact_mut(3) {
                px.copy_from_slice(&c);
            }
        }
    }

    pub fn outline(&mut self, r: Rect, t: i32, c: Rgb) {
        self.fill(Rect::new(r.x, r.y, r.w, t), c);
        self.fill(Rect::new(r.x, r.bottom() - t, r.w, t), c);
        self.fill(Rect::new(r.x, r.y, t, r.h), c);
        self.fill(Rect::new(r.right() - t, r.y, t, r.h), c);
    }
}

/// Two embedded fonts (Fira Sans, SIL Open Font License) that cover Latin and Cyrillic.
pub struct Text {
    regular: FontArc,
    bold: FontArc,
}

impl Text {
    pub fn new() -> Text {
        Text {
            regular: FontArc::try_from_slice(include_bytes!("../assets/FiraSans-Regular.ttf")).unwrap(),
            bold: FontArc::try_from_slice(include_bytes!("../assets/FiraSans-Bold.ttf")).unwrap(),
        }
    }

    fn font(&self, bold: bool) -> &FontArc {
        if bold {
            &self.bold
        } else {
            &self.regular
        }
    }

    pub fn width(&self, s: &str, px: f32, bold: bool) -> i32 {
        let f = self.font(bold).as_scaled(PxScale::from(px));
        let mut w = 0.0;
        let mut prev = None;
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(p) = prev {
                w += f.kern(p, id);
            }
            w += f.h_advance(id);
            prev = Some(id);
        }
        w.ceil() as i32
    }

    /// Draw text with its baseline at `y`. Returns the advance width.
    pub fn draw(&self, fr: &mut Frame, s: &str, x: i32, y: i32, px: f32, bold: bool, c: Rgb) -> i32 {
        let font = self.font(bold);
        let f = font.as_scaled(PxScale::from(px));
        let mut pen = x as f32;
        let mut prev = None;
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(p) = prev {
                pen += f.kern(p, id);
            }
            let g = id.with_scale_and_position(px, point(pen, y as f32));
            pen += f.h_advance(id);
            prev = Some(id);
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| {
                    let (px_, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if px_ < 0 || py < 0 || px_ >= fr.w || py >= fr.h {
                        return;
                    }
                    let a = (cov.clamp(0.0, 1.0) * 255.0) as u32;
                    let i = ((py * fr.w + px_) * 3) as usize;
                    for k in 0..3 {
                        let d = fr.buf[i + k] as u32;
                        fr.buf[i + k] = ((d * (255 - a) + c[k] as u32 * a) / 255) as u8;
                    }
                });
            }
        }
        (pen - x as f32).ceil() as i32
    }

    /// Draw one line of text centred in a box (shortened with "…" if too wide).
    pub fn draw_centered(&self, fr: &mut Frame, s: &str, r: Rect, px: f32, bold: bool, c: Rgb) {
        let s = self.ellipsize(s, px, bold, r.w - 8);
        let w = self.width(&s, px, bold);
        let baseline = r.y + (r.h as f32 / 2.0 + px * 0.35) as i32;
        self.draw(fr, &s, r.x + (r.w - w) / 2, baseline, px, bold, c);
    }

    /// Shorten `s` with a trailing "…" so it fits in `max_w` pixels.
    pub fn ellipsize(&self, s: &str, px: f32, bold: bool, max_w: i32) -> String {
        if self.width(s, px, bold) <= max_w {
            return s.to_string();
        }
        let mut chars: Vec<char> = s.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let t: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(&t, px, bold) <= max_w {
                return t;
            }
        }
        String::new()
    }

    /// Word-wrap into at most `max_lines` lines; the last line is shortened with "…" if needed.
    pub fn wrap(&self, s: &str, px: f32, bold: bool, max_w: i32, max_lines: usize) -> Vec<String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut i = 0;
        while i < words.len() {
            if lines.len() + 1 == max_lines {
                // last allowed line: take everything that is left
                let rest = if cur.is_empty() { words[i..].join(" ") } else { format!("{cur} {}", words[i..].join(" ")) };
                lines.push(self.ellipsize(&rest, px, bold, max_w));
                return lines;
            }
            let trial = if cur.is_empty() { words[i].to_string() } else { format!("{cur} {}", words[i]) };
            if cur.is_empty() || self.width(&trial, px, bold) <= max_w {
                cur = trial;
                i += 1;
            } else {
                lines.push(self.ellipsize(&std::mem::take(&mut cur), px, bold, max_w));
            }
        }
        if !cur.is_empty() {
            lines.push(self.ellipsize(&cur, px, bold, max_w));
        }
        lines
    }
}
