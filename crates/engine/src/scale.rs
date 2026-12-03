use crate::frame::{Frame, Gray, Rect};

/// Length of the shorter screen side after scaling.
pub const WORK: u32 = 720;

/// Converts between real screen pixels and the work size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkSize {
    pub width: u32,
    pub height: u32,
    screen: (u32, u32),
}

impl WorkSize {
    pub fn for_screen(width: u32, height: u32) -> Self {
        let k = WORK as f64 / width.min(height).max(1) as f64;
        let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
        WorkSize { width: side(width), height: side(height), screen: (width, height) }
    }

    fn ratio(&self) -> (f64, f64) {
        (self.screen.0 as f64 / self.width as f64, self.screen.1 as f64 / self.height as f64)
    }

    /// A point in the work size, as real screen pixels.
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        let (kx, ky) = self.ratio();
        ((x * kx).clamp(0.0, self.screen.0 as f64 - 1.0), (y * ky).clamp(0.0, self.screen.1 as f64 - 1.0))
    }

    /// A box on the real screen, as the nearest box in the work size (kept inside the picture).
    pub fn rect_from_screen(&self, r: Rect) -> Rect {
        let (kx, ky) = self.ratio();
        let x0 = ((r.x as f64 / kx).round() as u32).min(self.width - 1);
        let y0 = ((r.y as f64 / ky).round() as u32).min(self.height - 1);
        let x1 = (((r.x + r.w) as f64 / kx).round() as u32).clamp(x0 + 1, self.width);
        let y1 = (((r.y + r.h) as f64 / ky).round() as u32).clamp(y0 + 1, self.height);
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }
}

/// For every output position: which input positions to mix, and how much of each (sum = 1 << BITS).
struct Taps {
    start: Vec<u32>,
    weights: Vec<i32>,
    per: usize,
}
const BITS: i32 = 14;

impl Taps {
    /// Shrinking averages the covered input pixels. Growing mixes the two nearest ones.
    fn new(src: usize, dst: usize) -> Self {
        let ratio = src as f64 / dst as f64;
        let per = ratio.max(1.0).ceil() as usize + 1;
        let mut start = Vec::with_capacity(dst);
        let mut weights = vec![0i32; dst * per];
        for i in 0..dst {
            let mut raw = vec![0f64; per];
            let first;
            if ratio >= 1.0 {
                let (a, b) = (i as f64 * ratio, (i + 1) as f64 * ratio);
                first = a.floor() as usize;
                for (k, w) in raw.iter_mut().enumerate() {
                    let p = (first + k) as f64;
                    *w = (b.min(p + 1.0) - a.max(p)).max(0.0);
                }
            } else {
                let c = ((i as f64 + 0.5) * ratio - 0.5).clamp(0.0, (src - 1) as f64);
                first = c.floor() as usize;
                raw[0] = 1.0 - (c - first as f64);
                raw[1] = c - first as f64;
            }
            // Keep every tap inside the input.
            let shift = (first + per).saturating_sub(src).min(first);
            let from = first - shift;
            let row = &mut weights[i * per..][..per];
            let total: f64 = raw.iter().sum();
            let mut left = 1 << BITS;
            let mut biggest = 0;
            for (k, w) in raw.iter().enumerate() {
                let at = (first + k).min(src - 1) - from;
                let v = (w / total * (1 << BITS) as f64).round() as i32;
                row[at] += v;
                left -= v;
            }
            for k in 0..per {
                if row[k] > row[biggest] {
                    biggest = k;
                }
            }
            row[biggest] += left; // rounding leftovers, so flat areas keep their exact value
            start.push(from as u32);
        }
        Taps { start, weights, per }
    }
}

/// Resizes one channel. `at` reads the input byte at (row, column).
fn resize_plane(src: &[u8], sw: usize, sh: usize, step: usize, offset: usize, dw: usize, dh: usize) -> Vec<u8> {
    let (tx, ty) = (Taps::new(sw, dw), Taps::new(sh, dh));
    let half = 1 << (BITS - 1);
    // Only a few input rows are needed at a time, but holding them all keeps this simple.
    let mut mid = vec![0u8; dw * sh];
    for (y, out) in mid.chunks_exact_mut(dw).enumerate() {
        let row = &src[y * sw * step..][..sw * step];
        for (x, o) in out.iter_mut().enumerate() {
            let s = tx.start[x] as usize;
            let mut acc = half;
            for (k, w) in tx.weights[x * tx.per..][..tx.per].iter().enumerate() {
                let i = s + k;
                if i < sw {
                    acc += *w * row[i * step + offset] as i32;
                }
            }
            *o = (acc >> BITS) as u8;
        }
    }
    let mut out = vec![0u8; dw * dh];
    let mut acc = vec![0i32; dw];
    for (y, o) in out.chunks_exact_mut(dw).enumerate() {
        acc.fill(half);
        let s = ty.start[y] as usize;
        for (k, w) in ty.weights[y * ty.per..][..ty.per].iter().enumerate() {
            let i = s + k;
            if *w == 0 || i >= sh {
                continue;
            }
            for (a, v) in acc.iter_mut().zip(&mid[i * dw..][..dw]) {
                *a += *w * *v as i32;
            }
        }
        for (o, a) in o.iter_mut().zip(&acc) {
            *o = (*a >> BITS) as u8;
        }
    }
    out
}

impl Gray {
    pub fn resize(&self, width: usize, height: usize) -> Gray {
        if (width, height) == (self.width, self.height) {
            return self.clone();
        }
        let px = resize_plane(&self.px, self.width, self.height, 1, 0, width, height);
        Gray { width, height, px }
    }
}

impl Frame<'_> {
    /// The screenshot in gray at the work size.
    pub fn to_work(&self) -> (Gray, WorkSize) {
        let size = WorkSize::for_screen(self.width, self.height);
        (self.to_gray().resize(size.width as usize, size.height as usize), size)
    }
}

/// Resizes packed RGBA, keeping it opaque.
pub(crate) fn resize_rgba(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if (sw, sh) == (dw, dh) {
        return src.to_vec();
    }
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    let mut out = vec![255u8; dw * dh * 4];
    for c in 0..3 {
        let plane = resize_plane(src, sw, sh, 4, c, dw, dh);
        for (i, v) in plane.into_iter().enumerate() {
            out[i * 4 + c] = v;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: usize, h: usize, f: impl Fn(usize, usize) -> u8) -> Gray {
        Gray { width: w, height: h, px: (0..w * h).map(|i| f(i % w, i / w)).collect() }
    }

    #[test]
    fn work_size_keeps_the_shape() {
        let s = |w, h| (WorkSize::for_screen(w, h).width, WorkSize::for_screen(w, h).height);
        assert_eq!(s(1920, 1080), (1280, 720));
        assert_eq!(s(2400, 1080), (1600, 720));
        assert_eq!(s(1080, 2400), (720, 1600)); // portrait games
        assert_eq!(s(1280, 720), (1280, 720));
        assert_eq!(s(3840, 2160), (1280, 720));
        assert_eq!(s(1366, 768), (1281, 720));
    }

    #[test]
    fn points_go_back_to_the_real_screen() {
        let s = WorkSize::for_screen(1920, 1080);
        assert_eq!(s.to_screen(640.0, 360.0), (960.0, 540.0));
        assert_eq!(s.to_screen(9999.0, -5.0), (1919.0, 0.0)); // never outside
    }

    #[test]
    fn boxes_stay_inside_the_picture() {
        let s = WorkSize::for_screen(1920, 1080);
        assert_eq!(s.rect_from_screen(Rect { x: 300, y: 150, w: 90, h: 60 }), Rect { x: 200, y: 100, w: 60, h: 40 });
        let edge = s.rect_from_screen(Rect { x: 1919, y: 1079, w: 1, h: 1 });
        assert!(edge.x + edge.w <= 1280 && edge.y + edge.h <= 720 && edge.w >= 1 && edge.h >= 1);
    }

    #[test]
    fn flat_colour_survives_any_resize() {
        for v in [0u8, 1, 127, 254, 255] {
            let g = gray(37, 23, |_, _| v);
            for (w, h) in [(20, 11), (37, 23), (74, 46), (1, 1), (36, 22), (50, 10)] {
                assert!(g.resize(w, h).px.iter().all(|p| *p == v), "value {v} at {w}x{h}");
            }
        }
    }

    #[test]
    fn halving_averages_blocks_of_four() {
        let g = gray(4, 2, |x, y| [[10, 20, 100, 200], [30, 40, 100, 200]][y][x]);
        assert_eq!(g.resize(2, 1).px, vec![25, 150]);
    }

    #[test]
    fn shrinking_by_one_and_a_half_mixes_the_shared_pixel() {
        // 3 pixels become 2: each covers one and a half of the originals.
        let g = gray(3, 1, |x, _| [0, 90, 180][x]);
        assert_eq!(g.resize(2, 1).px, vec![30, 150]);
    }

    #[test]
    fn growing_stays_between_neighbours() {
        let g = gray(2, 1, |x, _| [0, 200][x]);
        let r = g.resize(8, 1).px;
        assert!(r.windows(2).all(|p| p[0] <= p[1]) && r[0] == 0 && r[7] == 200, "{r:?}");
    }

    #[test]
    fn colour_resize_matches_gray_resize_per_channel() {
        let src: Vec<u8> = (0..30 * 20).flat_map(|i| [(i % 256) as u8, (i * 7 % 256) as u8, (i * 13 % 256) as u8, 255]).collect();
        let out = resize_rgba(&src, 30, 20, 20, 14);
        for c in 0..3 {
            let plane = Gray { width: 30, height: 20, px: src.iter().skip(c).step_by(4).copied().collect() };
            let want = plane.resize(20, 14).px;
            let got: Vec<u8> = out.iter().skip(c).step_by(4).copied().collect();
            assert_eq!(got, want);
        }
        assert!(out.iter().skip(3).step_by(4).all(|a| *a == 255));
    }
}
