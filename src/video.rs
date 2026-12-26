//! H.264 decoding (OpenH264) and YUV -> 0x00RRGGBB conversion.

use anyhow::{anyhow, Result};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

/// Decoded picture, one `u32` (0x00RRGGBB) per pixel.
#[derive(Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    /// Incremented for every decoded picture.
    pub seq: u64,
}

/// Latest frame shared between the decoder thread and the window.
/// The decoder overwrites it in place, so no allocation happens per frame and
/// a slow window simply skips pictures instead of building up latency.
#[derive(Default)]
pub struct SharedFrame {
    pub frame: Mutex<Frame>,
    /// Set by the decoder when it notified the window; cleared by the window.
    pub pending: AtomicBool,
}

pub struct VideoDecoder {
    dec: Decoder,
}

fn clamp8(v: i32) -> u32 {
    v.clamp(0, 255) as u32
}

/// BT.601 limited range, integer arithmetic.
#[inline]
fn yuv_px(y: u8, u: u8, v: u8) -> u32 {
    let c = (i32::from(y) - 16).max(0) * 298;
    let d = i32::from(u) - 128;
    let e = i32::from(v) - 128;
    let r = clamp8((c + 409 * e + 128) >> 8);
    let g = clamp8((c - 100 * d - 208 * e + 128) >> 8);
    let b = clamp8((c + 516 * d + 128) >> 8);
    (r << 16) | (g << 8) | b
}

pub fn yuv_to_frame<S: YUVSource>(src: &S, out: &mut Frame) {
    let (w, h) = src.dimensions();
    let (sy, su, sv) = src.strides();
    let (py, pu, pv) = (src.y(), src.u(), src.v());
    if out.w != w || out.h != h || out.px.len() != w * h {
        out.w = w;
        out.h = h;
        out.px.clear();
        out.px.resize(w * h, 0);
    }
    for row in 0..h {
        let yrow = &py[row * sy..row * sy + w];
        let urow = &pu[(row / 2) * su..];
        let vrow = &pv[(row / 2) * sv..];
        let dst = &mut out.px[row * w..(row + 1) * w];
        for (x, d) in dst.iter_mut().enumerate() {
            *d = yuv_px(yrow[x], urow[x / 2], vrow[x / 2]);
        }
    }
    out.seq += 1;
}

impl VideoDecoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            dec: Decoder::new().map_err(|e| anyhow!("cannot start the H.264 decoder: {e}"))?,
        })
    }

    /// Feed one packet. Returns true when `out` now holds a new picture.
    pub fn push(&mut self, packet: &[u8], out: &mut Frame) -> Result<bool> {
        match self.dec.decode(packet) {
            Ok(Some(yuv)) => {
                yuv_to_frame(&yuv, out);
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) => Err(anyhow!("H.264 decode error: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_conversion_matches_bt601() {
        // black, white, mid grey
        assert_eq!(yuv_px(16, 128, 128), 0x000000);
        assert_eq!(yuv_px(235, 128, 128), 0xffffff);
        let g = yuv_px(126, 128, 128);
        assert_eq!((g >> 16) & 0xff, (g >> 8) & 0xff);
        // pure red is about Y=82 U=90 V=240
        let r = yuv_px(82, 90, 240);
        assert!(
            (r >> 16) & 0xff > 240 && (r >> 8) & 0xff < 10 && r & 0xff < 10,
            "{r:06x}"
        );
        // out of range input never wraps
        let _ = yuv_px(0, 0, 255);
        let _ = yuv_px(255, 255, 0);
    }

    struct Planar {
        w: usize,
        h: usize,
        y: Vec<u8>,
        u: Vec<u8>,
        v: Vec<u8>,
    }
    impl YUVSource for Planar {
        fn dimensions(&self) -> (usize, usize) {
            (self.w, self.h)
        }
        fn strides(&self) -> (usize, usize, usize) {
            (self.w, self.w / 2, self.w / 2)
        }
        fn y(&self) -> &[u8] {
            &self.y
        }
        fn u(&self) -> &[u8] {
            &self.u
        }
        fn v(&self) -> &[u8] {
            &self.v
        }
    }

    #[test]
    fn converts_a_picture_and_reuses_the_buffer() {
        let src = Planar {
            w: 4,
            h: 2,
            y: vec![16; 8],
            u: vec![128; 2],
            v: vec![128; 2],
        };
        let mut f = Frame::default();
        yuv_to_frame(&src, &mut f);
        assert_eq!((f.w, f.h, f.px.len(), f.seq), (4, 2, 8, 1));
        assert!(f.px.iter().all(|p| *p == 0));
        let ptr = f.px.as_ptr();
        yuv_to_frame(&src, &mut f);
        assert_eq!(f.px.as_ptr(), ptr, "buffer must be reused");
        assert_eq!(f.seq, 2);
    }
}
