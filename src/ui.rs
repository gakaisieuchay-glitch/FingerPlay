//! Software drawing: scaled video, overlay markers for the key map, text.
//! Everything works on a plain `&mut [u32]` (0x00RRGGBB), so it is testable
//! without a window.

use crate::config::{AimMode, Bind, HandleKind, Keymap};
use crate::keys::short_label;
use font8x8::{UnicodeFonts, BASIC_FONTS};

pub const WHITE: u32 = 0xe8e8e8;
pub const GREEN: u32 = 0x40ff80;
pub const AMBER: u32 = 0xffc040;
pub const RED: u32 = 0xff5050;
pub const DARK: u32 = 0x101010;

/// Where the phone picture sits inside the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl View {
    /// Largest rectangle with the phone's aspect ratio, centred in the window.
    pub fn fit(win_w: u32, win_h: u32, frame_w: usize, frame_h: usize) -> View {
        let (ww, wh) = (f64::from(win_w), f64::from(win_h));
        if frame_w == 0 || frame_h == 0 {
            return View {
                x: 0.0,
                y: 0.0,
                w: ww,
                h: wh,
            };
        }
        let scale = (ww / frame_w as f64).min(wh / frame_h as f64);
        let (w, h) = (
            (frame_w as f64 * scale).floor(),
            (frame_h as f64 * scale).floor(),
        );
        View {
            x: ((ww - w) / 2.0).floor(),
            y: ((wh - h) / 2.0).floor(),
            w,
            h,
        }
    }

    pub fn to_px(&self, p: [f64; 2]) -> (f64, f64) {
        (self.x + p[0] * self.w, self.y + p[1] * self.h)
    }

    /// Window pixel -> fraction of the phone screen, clamped to [0, 1].
    pub fn from_px(&self, x: f64, y: f64) -> (f64, f64) {
        if self.w <= 0.0 || self.h <= 0.0 {
            return (0.5, 0.5);
        }
        (
            ((x - self.x) / self.w).clamp(0.0, 1.0),
            ((y - self.y) / self.h).clamp(0.0, 1.0),
        )
    }

    pub fn min_dim(&self) -> f64 {
        self.w.min(self.h)
    }
}

pub struct Canvas<'a> {
    pub buf: &'a mut [u32],
    pub w: usize,
    pub h: usize,
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u32], w: usize, h: usize) -> Self {
        debug_assert!(buf.len() >= w * h);
        Canvas { buf, w, h }
    }

    pub fn clear(&mut self, c: u32) {
        self.buf[..self.w * self.h].fill(c);
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: u32, alpha: u8) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let i = y as usize * self.w + x as usize;
        if alpha == 255 {
            self.buf[i] = c;
            return;
        }
        let a = u32::from(alpha);
        let d = self.buf[i];
        let mix = |s: u32, d: u32| (s * a + d * (255 - a)) / 255;
        let r = mix((c >> 16) & 0xff, (d >> 16) & 0xff);
        let g = mix((c >> 8) & 0xff, (d >> 8) & 0xff);
        let b = mix(c & 0xff, d & 0xff);
        self.buf[i] = (r << 16) | (g << 8) | b;
    }

    /// Nearest-neighbour scaled copy of a picture into a rectangle.
    pub fn blit_scaled(&mut self, src: &[u32], sw: usize, sh: usize, view: &View) {
        if sw == 0 || sh == 0 || src.len() < sw * sh {
            return;
        }
        let (dx0, dy0) = (view.x as i64, view.y as i64);
        let (dw, dh) = (view.w as i64, view.h as i64);
        if dw <= 0 || dh <= 0 {
            return;
        }
        let xs: Vec<usize> = (0..dw).map(|x| ((x * sw as i64) / dw) as usize).collect();
        for y in 0..dh {
            let wy = dy0 + y;
            if wy < 0 || wy >= self.h as i64 {
                continue;
            }
            let srow = &src[(((y * sh as i64) / dh) as usize) * sw..][..sw];
            let (x_from, x_to) = ((-dx0).max(0), (self.w as i64 - dx0).min(dw));
            if x_from >= x_to {
                continue;
            }
            let drow = &mut self.buf[wy as usize * self.w..][..self.w];
            if dw == sw as i64 {
                let n = (x_to - x_from) as usize;
                drow[(dx0 + x_from) as usize..][..n].copy_from_slice(&srow[x_from as usize..][..n]);
            } else {
                for x in x_from..x_to {
                    drow[(dx0 + x) as usize] = srow[xs[x as usize]];
                }
            }
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, alpha: u8) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                self.blend(xx, yy, c, alpha);
            }
        }
    }

    pub fn disc(&mut self, cx: f64, cy: f64, r: f64, c: u32, alpha: u8) {
        self.ring(cx, cy, 0.0, r, c, alpha);
    }

    /// Pixels whose distance from the centre is in `[inner, outer]`.
    pub fn ring(&mut self, cx: f64, cy: f64, inner: f64, outer: f64, c: u32, alpha: u8) {
        let (x0, x1) = (
            (cx - outer).floor() as i32 - 1,
            (cx + outer).ceil() as i32 + 1,
        );
        let (y0, y1) = (
            (cy - outer).floor() as i32 - 1,
            (cy + outer).ceil() as i32 + 1,
        );
        for y in y0.max(0)..=y1.min(self.h as i32 - 1) {
            for x in x0.max(0)..=x1.min(self.w as i32 - 1) {
                let d =
                    ((f64::from(x) + 0.5 - cx).powi(2) + (f64::from(y) + 0.5 - cy).powi(2)).sqrt();
                if d >= inner && d <= outer {
                    self.blend(x, y, c, alpha);
                }
            }
        }
    }

    pub fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, thick: i32, c: u32, alpha: u8) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = f64::from(i) / f64::from(steps);
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            self.fill_rect(
                x as i32 - thick / 2,
                y as i32 - thick / 2,
                thick,
                thick,
                c,
                alpha,
            );
        }
    }

    pub fn text_width(s: &str, scale: i32) -> i32 {
        s.chars().count() as i32 * 8 * scale
    }

    pub fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: u32, alpha: u8) {
        for (i, ch) in s.chars().enumerate() {
            let Some(glyph) = BASIC_FONTS.get(ch.to_ascii_uppercase()) else {
                continue;
            };
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        self.fill_rect(
                            x + (i as i32 * 8 + col) * scale,
                            y + row as i32 * scale,
                            scale,
                            scale,
                            c,
                            alpha,
                        );
                    }
                }
            }
        }
    }

    pub fn text_centered(&mut self, cx: f64, cy: f64, s: &str, scale: i32, c: u32, alpha: u8) {
        let w = Self::text_width(s, scale);
        self.text(cx as i32 - w / 2, cy as i32 - 4 * scale, s, scale, c, alpha);
    }

    /// Text on a dark translucent plate (readable on any picture).
    pub fn badge(&mut self, x: i32, y: i32, s: &str, scale: i32, c: u32) {
        let w = Self::text_width(s, scale);
        self.fill_rect(x - 4, y - 3, w + 8, 8 * scale + 6, DARK, 190);
        self.text(x, y, s, scale, c, 255);
    }
}

/// What the overlay should highlight.
#[derive(Default)]
pub struct OverlayState {
    pub active: Vec<bool>,
    pub editing: bool,
    pub hover: Option<usize>,
    pub selected: Option<usize>,
}

fn marker_radius(v: &View) -> f64 {
    (0.034 * v.min_dim()).max(13.0)
}

fn label(cv: &mut Canvas, cx: f64, cy: f64, s: &str, r: f64, c: u32) {
    let scale = if r >= 22.0 && s.len() <= 3 { 2 } else { 1 };
    cv.text_centered(cx, cy, s, scale, c, 255);
}

/// Draw the key map on top of the picture.
pub fn draw_overlay(cv: &mut Canvas, v: &View, km: &Keymap, st: &OverlayState) {
    let mr = marker_radius(v);
    for (i, b) in km.binds.iter().enumerate() {
        let on = st.active.get(i).copied().unwrap_or(false);
        let sel = st.selected == Some(i) || st.hover == Some(i);
        let col = if sel && st.editing {
            RED
        } else if on {
            GREEN
        } else if st.editing {
            AMBER
        } else {
            WHITE
        };
        let fill_a = if on { 120 } else { 55 };
        match b {
            Bind::Button {
                key, pos: Some(p), ..
            }
            | Bind::Chat {
                key, pos: Some(p), ..
            } => {
                let (x, y) = v.to_px(*p);
                cv.disc(x, y, mr, col, fill_a);
                cv.ring(x, y, mr - 2.0, mr, col, 230);
                label(cv, x, y, &short_label(key), mr, col);
            }
            Bind::Button { .. } | Bind::Chat { .. } | Bind::AndroidKey { .. } => {}
            Bind::Joystick {
                up,
                down,
                left,
                right,
                pos,
                radius,
                ..
            } => {
                let (x, y) = v.to_px(*pos);
                let r = radius * v.min_dim();
                cv.disc(x, y, r, col, if on { 70 } else { 30 });
                cv.ring(x, y, r - 2.0, r, col, 200);
                cv.disc(x, y, mr * 0.45, col, 200);
                let off = r + mr * 0.2;
                for (k, dx, dy) in [
                    (up, 0.0, -off),
                    (down, 0.0, off),
                    (left, -off, 0.0),
                    (right, off, 0.0),
                ] {
                    let (lx, ly) = (x + dx * 0.72, y + dy * 0.72);
                    cv.disc(lx, ly, mr * 0.6, DARK, 170);
                    label(cv, lx, ly, &short_label(k), mr * 0.6, col);
                }
            }
            Bind::Look { pos, radius, .. } => {
                let (x, y) = v.to_px(*pos);
                let r = radius * v.min_dim();
                cv.ring(x, y, r - 1.5, r, col, if on { 230 } else { 140 });
                cv.line(x - 8.0, y, x + 8.0, y, 2, col, 200);
                cv.line(x, y - 8.0, x, y + 8.0, 2, col, 200);
                cv.text_centered(x, y - r - 10.0, "LOOK", 1, col, 255);
            }
            Bind::Aim {
                key,
                pos,
                radius,
                mode,
                origin,
                ..
            } => {
                let (x, y) = v.to_px(*pos);
                let r = radius * v.min_dim();
                cv.ring(x, y, r - 1.0, r, col, if on { 230 } else { 110 });
                cv.disc(x, y, mr, col, fill_a);
                cv.ring(x, y, mr - 2.0, mr, col, 230);
                label(cv, x, y, &short_label(key), mr, col);
                if *mode == AimMode::Cursor {
                    let (ox, oy) = v.to_px(origin.unwrap_or([0.5, 0.5]));
                    cv.line(ox - 7.0, oy, ox + 7.0, oy, 2, col, 200);
                    cv.line(ox, oy - 7.0, ox, oy + 7.0, 2, col, 200);
                    cv.text_centered(ox, oy + 16.0, "HERO", 1, col, 255);
                }
            }
            Bind::Swipe { key, from, to, .. } => {
                let (x0, y0) = v.to_px(*from);
                let (x1, y1) = v.to_px(*to);
                cv.line(x0, y0, x1, y1, 2, col, 180);
                cv.disc(x1, y1, mr * 0.4, col, 200);
                cv.disc(x0, y0, mr, col, fill_a);
                cv.ring(x0, y0, mr - 2.0, mr, col, 230);
                label(cv, x0, y0, &short_label(key), mr, col);
            }
        }
    }
    if st.editing {
        for h in km.handles() {
            let (x, y) = v.to_px(h.pos);
            let hot = st.selected == Some(h.bind) || st.hover == Some(h.bind);
            let r = marker_radius(v) + 4.0;
            cv.ring(x, y, r, r + 2.0, if hot { RED } else { AMBER }, 255);
            if matches!(h.kind, HandleKind::To) {
                cv.text_centered(x, y - r - 8.0, &h.label, 1, AMBER, 255);
            }
        }
    }
}

/// Window-pixel hit test for the editor: the handle under the pointer, if any.
pub fn hit_handle(km: &Keymap, v: &View, px: f64, py: f64) -> Option<(usize, HandleKind)> {
    let reach = marker_radius(v) * 1.5;
    km.handles()
        .into_iter()
        .map(|h| {
            let (x, y) = v.to_px(h.pos);
            (((x - px).powi(2) + (y - py).powi(2)).sqrt(), h)
        })
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| (h.bind, h.kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(buf: &[u32], c: u32) -> usize {
        buf.iter().filter(|p| **p == c).count()
    }

    #[test]
    fn view_keeps_aspect_and_centres() {
        let v = View::fit(1000, 1000, 1280, 576);
        assert_eq!((v.w, v.h), (1000.0, 450.0));
        assert_eq!((v.x, v.y), (0.0, 275.0));
        let v = View::fit(640, 360, 1280, 576);
        assert!((v.w / v.h - 1280.0 / 576.0).abs() < 0.02);
        assert_eq!(View::fit(100, 100, 0, 0).w, 100.0);
    }

    #[test]
    fn pixel_fraction_round_trip() {
        let v = View {
            x: 100.0,
            y: 50.0,
            w: 800.0,
            h: 400.0,
        };
        assert_eq!(v.to_px([0.5, 0.5]), (500.0, 250.0));
        assert_eq!(v.from_px(500.0, 250.0), (0.5, 0.5));
        assert_eq!(v.from_px(0.0, 0.0), (0.0, 0.0)); // outside -> clamped
        assert_eq!(v.from_px(5000.0, 5000.0), (1.0, 1.0));
    }

    #[test]
    fn blit_scales_with_nearest_neighbour() {
        // 2x2 source: A B / C D scaled to 4x4 at offset (1,1) inside a 6x6 canvas
        let src = [1u32, 2, 3, 4];
        let mut buf = vec![0u32; 36];
        let mut cv = Canvas::new(&mut buf, 6, 6);
        cv.blit_scaled(
            &src,
            2,
            2,
            &View {
                x: 1.0,
                y: 1.0,
                w: 4.0,
                h: 4.0,
            },
        );
        let row = |y: usize| buf[y * 6..y * 6 + 6].to_vec();
        assert_eq!(row(0), vec![0; 6]);
        assert_eq!(row(1), vec![0, 1, 1, 2, 2, 0]);
        assert_eq!(row(2), vec![0, 1, 1, 2, 2, 0]);
        assert_eq!(row(3), vec![0, 3, 3, 4, 4, 0]);
        assert_eq!(row(5), vec![0; 6]);
    }

    #[test]
    fn blit_one_to_one_and_clipping_never_panic() {
        let src: Vec<u32> = (0..16).collect();
        let mut buf = vec![0u32; 9];
        let mut cv = Canvas::new(&mut buf, 3, 3);
        cv.blit_scaled(
            &src,
            4,
            4,
            &View {
                x: 0.0,
                y: 0.0,
                w: 4.0,
                h: 4.0,
            },
        ); // wider than the canvas
        assert_eq!(&buf[..3], &[0, 1, 2]);
        let mut cv = Canvas::new(&mut buf, 3, 3);
        cv.blit_scaled(
            &src,
            4,
            4,
            &View {
                x: -2.0,
                y: -2.0,
                w: 8.0,
                h: 8.0,
            },
        );
        cv.blit_scaled(
            &src,
            4,
            4,
            &View {
                x: 50.0,
                y: 50.0,
                w: 8.0,
                h: 8.0,
            },
        );
    }

    #[test]
    fn primitives_draw_and_blend() {
        let mut buf = vec![0u32; 40 * 40];
        let mut cv = Canvas::new(&mut buf, 40, 40);
        cv.disc(20.0, 20.0, 5.0, 0xffffff, 255);
        assert!(count(&buf, 0xffffff) > 60 && count(&buf, 0xffffff) < 100);
        let mut cv = Canvas::new(&mut buf, 40, 40);
        cv.blend(0, 0, 0xffffff, 128);
        assert_eq!(buf[0], 0x808080);
        let mut cv = Canvas::new(&mut buf, 40, 40);
        cv.blend(-1, 5, 1, 255);
        cv.blend(40, 5, 1, 255);
        cv.text(2, 2, "W 1", 1, 0x123456, 255);
        assert!(count(&buf, 0x123456) > 10);
    }

    #[test]
    fn overlay_draws_every_bind_kind_and_editor_hits_work() {
        let (km, w) = Keymap::parse(
            r#"
[[bind]]
type = "joystick"
up = "W"
down = "S"
left = "A"
right = "D"
pos = [0.2, 0.7]
[[bind]]
type = "button"
key = "Space"
pos = [0.9, 0.8]
[[bind]]
type = "look"
pos = [0.6, 0.4]
[[bind]]
type = "aim"
key = "Q"
pos = [0.8, 0.5]
[[bind]]
type = "swipe"
key = "G"
from = [0.5, 0.8]
to = [0.5, 0.4]
[[bind]]
type = "chat"
key = "Enter"
pos = [0.3, 0.1]
"#,
        )
        .unwrap();
        assert!(w.is_empty());
        let v = View::fit(1280, 576, 1280, 576);
        let mut buf = vec![0u32; 1280 * 576];
        let mut cv = Canvas::new(&mut buf, 1280, 576);
        draw_overlay(
            &mut cv,
            &v,
            &km,
            &OverlayState {
                active: vec![true; 6],
                ..Default::default()
            },
        );
        assert!(
            count(&buf, GREEN) > 200,
            "active markers use the active colour"
        );
        // editor: handles are hit within reach, nothing far away
        let (px, py) = v.to_px([0.9, 0.8]);
        assert_eq!(
            hit_handle(&km, &v, px + 3.0, py - 2.0),
            Some((1, HandleKind::Pos))
        );
        assert_eq!(hit_handle(&km, &v, 5.0, 5.0), None);
        let mut cv = Canvas::new(&mut buf, 1280, 576);
        draw_overlay(
            &mut cv,
            &v,
            &km,
            &OverlayState {
                editing: true,
                selected: Some(1),
                ..Default::default()
            },
        );
        assert!(count(&buf, RED) > 50 && count(&buf, AMBER) > 50);
    }
}
