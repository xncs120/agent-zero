use crate::frame::{Gray, Rect};
use realfft::RealFftPlanner;
use rustfft::{FftPlanner, num_complex::Complex};

/// Where an image was found, in the pixels of the picture that was searched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub rect: Rect,
    /// 1.0 is a perfect match. Unrelated areas usually stay below about 0.7.
    pub score: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeedleError {
    /// Every pixel is nearly the same, so it would "match" any plain area.
    TooPlain,
    TooSmall,
}

impl std::fmt::Display for NeedleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NeedleError::TooPlain => "This area is almost one flat colour, so it can't be told apart from other plain areas. Pick something with text or an icon in it.",
            NeedleError::TooSmall => "This area is too small. Make the box bigger.",
        })
    }
}

/// An image to look for, prepared once and reused.
pub struct Needle {
    width: usize,
    height: usize,
    /// Pixel values with the average removed.
    centred: Vec<f32>,
    norm: f64,
}

/// Spread of gray levels (standard deviation) below which an image counts as plain.
const MIN_CONTRAST: f64 = 4.0;

impl Needle {
    pub fn new(g: &Gray) -> Result<Needle, NeedleError> {
        if g.width < 6 || g.height < 6 {
            return Err(NeedleError::TooSmall);
        }
        let n = g.px.len() as f64;
        let mean = g.px.iter().map(|p| *p as f64).sum::<f64>() / n;
        let var = g.px.iter().map(|p| (*p as f64 - mean).powi(2)).sum::<f64>();
        if (var / n).sqrt() < MIN_CONTRAST {
            return Err(NeedleError::TooPlain);
        }
        Ok(Needle {
            width: g.width,
            height: g.height,
            centred: g.px.iter().map(|p| (*p as f64 - mean) as f32).collect(),
            norm: var.sqrt(),
        })
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }
}

/// Finds needles with zero-mean normalised cross-correlation: the score ignores overall brightness
/// and contrast changes. Done with FFTs, so the cost barely depends on the needle's size.
#[derive(Default)]
pub struct Matcher {
    real: Option<RealFftPlanner<f32>>,
    complex: Option<FftPlanner<f32>>,
}

impl Matcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// The best place for `needle`, optionally only inside `area`. None when it doesn't fit.
    pub fn best(&mut self, hay: &Gray, needle: &Needle, area: Option<Rect>) -> Option<Hit> {
        self.candidates(hay, needle, area, f32::INFINITY, 1).into_iter().next()
    }

    /// Up to `max` separate places that score at least `min_score`, best first. The very best place
    /// is always included, even when it scores lower.
    pub fn candidates(&mut self, hay: &Gray, needle: &Needle, area: Option<Rect>, min_score: f32, max: usize) -> Vec<Hit> {
        let cropped;
        let (pic, ox, oy) = match area {
            Some(r) => match hay.crop(r) {
                Some(c) => {
                    cropped = c;
                    (&cropped, r.x, r.y)
                }
                None => return vec![],
            },
            None => (hay, 0, 0),
        };
        let (w, h, nw, nh) = (pic.width, pic.height, needle.width, needle.height);
        if nw > w || nh > h || max == 0 {
            return vec![];
        }
        let corr = self.correlate(pic, needle);
        let sums = Sums::new(pic);
        let n = (nw * nh) as f64;
        // Windows flatter than this hold no detail, only noise.
        let min_var = n * 1.5;
        let mut best: Option<(f32, usize, usize)> = None;
        let mut good: Vec<(f32, usize, usize)> = vec![];
        for y in 0..=h - nh {
            for x in 0..=w - nw {
                let (s, s2) = sums.window(x, y, nw, nh);
                let var = s2 - s * s / n;
                if var < min_var {
                    continue;
                }
                let score = (corr.at(x, y) as f64 / (var.sqrt() * needle.norm)) as f32;
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, x, y));
                }
                if score >= min_score {
                    good.push((score, x, y));
                }
            }
        }
        good.extend(best);
        good.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(f32, usize, usize)> = vec![];
        for c in good {
            let far = |o: &(f32, usize, usize)| c.1.abs_diff(o.1) * 2 >= nw || c.2.abs_diff(o.2) * 2 >= nh;
            if out.iter().all(far) {
                out.push(c);
                if out.len() == max {
                    break;
                }
            }
        }
        out.into_iter()
            .map(|(score, x, y)| Hit {
                rect: Rect { x: x as u32 + ox, y: y as u32 + oy, w: nw as u32, h: nh as u32 },
                score: score.clamp(-1.0, 1.0),
            })
            .collect()
    }

    fn correlate(&mut self, pic: &Gray, needle: &Needle) -> Corr {
        let (w, h) = (pic.width, pic.height);
        let fw = even_smooth(w);
        let fh = smooth(h);
        let cw = fw / 2 + 1;
        let real = self.real.get_or_insert_with(RealFftPlanner::new);
        let complex = self.complex.get_or_insert_with(FftPlanner::new);
        let (row_fwd, row_inv) = (real.plan_fft_forward(fw), real.plan_fft_inverse(fw));
        let (col_fwd, col_inv) = (complex.plan_fft_forward(fh), complex.plan_fft_inverse(fh));
        let zero = Complex::new(0f32, 0f32);

        // Spectrum of a picture that fills the top-left of the fw x fh area, stored column by column.
        let spectrum = |fill: &dyn Fn(usize, &mut [f32]), rows: usize| {
            let mut tmp = vec![zero; cw * rows];
            let mut row = vec![0f32; fw];
            for y in 0..rows {
                row.fill(0.0);
                fill(y, &mut row);
                row_fwd.process(&mut row, &mut tmp[y * cw..][..cw]).expect("buffer sizes match the plan");
            }
            let mut cols = vec![zero; cw * fh];
            for x in 0..cw {
                for y in 0..rows {
                    cols[x * fh + y] = tmp[y * cw + x];
                }
            }
            col_fwd.process(&mut cols);
            cols
        };

        // The needle averages to zero, so removing the picture's mean changes nothing except that
        // it keeps the numbers small, which keeps f32 accurate.
        let mean = pic.px.iter().map(|p| *p as f64).sum::<f64>() / pic.px.len() as f64;
        let mean = mean as f32;
        let mut a = spectrum(
            &|y, row| {
                for (o, p) in row.iter_mut().zip(&pic.px[y * w..][..w]) {
                    *o = *p as f32 - mean;
                }
            },
            h,
        );
        let b = spectrum(&|y, row| row[..needle.width].copy_from_slice(&needle.centred[y * needle.width..][..needle.width]), needle.height);
        for (p, q) in a.iter_mut().zip(&b) {
            *p *= q.conj();
        }
        col_inv.process(&mut a);

        let rows = h - needle.height + 1;
        let cols = w - needle.width + 1;
        let scale = 1.0 / (fw * fh) as f32;
        let mut out = vec![0f32; rows * cols];
        let mut spec = vec![zero; cw];
        let mut row = vec![0f32; fw];
        for y in 0..rows {
            for x in 0..cw {
                spec[x] = a[x * fh + y];
            }
            spec[0].im = 0.0;
            spec[cw - 1].im = 0.0;
            row_inv.process(&mut spec, &mut row).expect("buffer sizes match the plan");
            for (o, v) in out[y * cols..][..cols].iter_mut().zip(&row) {
                *o = v * scale;
            }
        }
        Corr { cols, v: out }
    }
}

struct Corr {
    cols: usize,
    v: Vec<f32>,
}
impl Corr {
    fn at(&self, x: usize, y: usize) -> f32 {
        self.v[y * self.cols + x]
    }
}

/// Running totals, so the sum of any window costs four lookups.
struct Sums {
    stride: usize,
    s: Vec<u32>,
    s2: Vec<u64>,
}
impl Sums {
    fn new(g: &Gray) -> Sums {
        let stride = g.width + 1;
        let mut s = vec![0u32; stride * (g.height + 1)];
        let mut s2 = vec![0u64; stride * (g.height + 1)];
        for y in 0..g.height {
            let (mut a, mut b) = (0u32, 0u64);
            for x in 0..g.width {
                let v = g.px[y * g.width + x] as u32;
                a += v;
                b += (v * v) as u64;
                s[(y + 1) * stride + x + 1] = s[y * stride + x + 1] + a;
                s2[(y + 1) * stride + x + 1] = s2[y * stride + x + 1] + b;
            }
        }
        Sums { stride, s, s2 }
    }
    fn window(&self, x: usize, y: usize, w: usize, h: usize) -> (f64, f64) {
        let (a, b, c, d) = (y * self.stride + x, y * self.stride + x + w, (y + h) * self.stride + x, (y + h) * self.stride + x + w);
        let s = (self.s[d] - self.s[c]) - (self.s[b] - self.s[a]);
        let s2 = (self.s2[d] - self.s2[c]) - (self.s2[b] - self.s2[a]);
        (s as f64, s2 as f64)
    }
}

/// The next size that only has small factors, which FFTs handle fastest.
fn smooth(n: usize) -> usize {
    (n..)
        .find(|m| {
            let mut k = *m;
            for p in [2, 3, 5] {
                while k.is_multiple_of(p) {
                    k /= p;
                }
            }
            k == 1
        })
        .expect("there is always a larger smooth number")
}
fn even_smooth(n: usize) -> usize {
    let mut m = smooth(n);
    while m % 2 == 1 {
        m = smooth(m + 1);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 >> 8
        }
    }

    /// A screen-like picture: gradient background with many random boxes on top.
    fn screen(w: usize, h: usize, seed: u64) -> Gray {
        let mut r = Rng(seed * 2 + 1);
        for _ in 0..20 {
            r.next();
        }
        let mut px: Vec<u8> = (0..w * h).map(|i| ((i % w) * 90 / w + (i / w) * 70 / h) as u8).collect();
        for _ in 0..300 {
            let (x0, y0) = (r.next() as usize % w, r.next() as usize % h);
            let (bw, bh) = (5 + r.next() as usize % 90, 5 + r.next() as usize % 40);
            let v = r.next() as u8;
            for y in y0..(y0 + bh).min(h) {
                for x in x0..(x0 + bw).min(w) {
                    px[y * w + x] = v;
                }
            }
        }
        Gray { width: w, height: h, px }
    }

    /// The slow, obviously correct way to compute the score.
    fn plain_score(g: &Gray, n: &Gray, x: usize, y: usize) -> f64 {
        let win = g.crop(Rect { x: x as u32, y: y as u32, w: n.width as u32, h: n.height as u32 }).unwrap();
        let m = |v: &[u8]| v.iter().map(|p| *p as f64).sum::<f64>() / v.len() as f64;
        let (a, b) = (m(&win.px), m(&n.px));
        let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for (p, q) in win.px.iter().zip(&n.px) {
            let (p, q) = (*p as f64 - a, *q as f64 - b);
            ab += p * q;
            aa += p * p;
            bb += q * q;
        }
        if aa == 0.0 { -1.0 } else { ab / (aa * bb).sqrt() }
    }

    #[test]
    fn finds_an_exact_crop_anywhere_including_every_corner() {
        let g = screen(320, 180, 5);
        let mut m = Matcher::new();
        for (x, y) in [(0, 0), (320 - 48, 0), (0, 180 - 30), (320 - 48, 180 - 30), (137, 71)] {
            let r = Rect { x, y, w: 48, h: 30 };
            let Ok(n) = Needle::new(&g.crop(r).unwrap()) else { continue };
            let hit = m.best(&g, &n, None).unwrap();
            assert_eq!(hit.rect, r);
            assert!(hit.score > 0.999, "{hit:?}");
        }
    }

    #[test]
    fn agrees_with_the_slow_method() {
        let g = screen(90, 60, 11);
        let n = g.crop(Rect { x: 30, y: 20, w: 17, h: 11 }).unwrap();
        let other = screen(90, 60, 12);
        for pic in [&g, &other] {
            let hit = Matcher::new().best(pic, &Needle::new(&n).unwrap(), None).unwrap();
            let mut want = (-2.0, 0, 0);
            for y in 0..=60 - 11 {
                for x in 0..=90 - 17 {
                    let s = plain_score(pic, &n, x, y);
                    if s > want.0 + 1e-9 {
                        want = (s, x, y);
                    }
                }
            }
            assert!((hit.score as f64 - want.0).abs() < 2e-3, "{hit:?} vs {want:?}");
            let at = plain_score(pic, &n, hit.rect.x as usize, hit.rect.y as usize);
            assert!((at - want.0).abs() < 2e-3);
        }
    }

    #[test]
    fn survives_noise_and_brightness_changes() {
        let g = screen(640, 360, 3);
        let r = Rect { x: 410, y: 222, w: 70, h: 34 };
        let n = Needle::new(&g.crop(r).unwrap()).unwrap();
        let mut rng = Rng(99);
        let noisy = Gray { px: g.px.iter().map(|p| (*p as f64 * 0.8 + 20.0 + (rng.next() % 17) as f64 - 8.0).clamp(0.0, 255.0) as u8).collect(), ..g.clone() };
        let hit = Matcher::new().best(&noisy, &n, None).unwrap();
        assert_eq!(hit.rect, r);
        assert!(hit.score > 0.9, "{hit:?}");
    }

    #[test]
    fn a_missing_image_scores_low() {
        let g = screen(640, 360, 3);
        // A needle with a fair amount of detail; a single plain edge would match many places.
        let n = Needle::new(&g.crop(Rect { x: 300, y: 150, w: 150, h: 80 }).unwrap()).unwrap();
        for seed in 70..80 {
            let hit = Matcher::new().best(&screen(640, 360, seed), &n, None).unwrap();
            assert!(hit.score < 0.75, "{hit:?}");
        }
    }

    #[test]
    fn candidates_are_separate_places_in_order() {
        let mut g = screen(320, 180, 3);
        let stamp = screen(40, 24, 9);
        for (px, py) in [(20, 20), (200, 30), (120, 140)] {
            for y in 0..24 {
                g.px[(py + y) * 320 + px..][..40].copy_from_slice(&stamp.px[y * 40..][..40]);
            }
        }
        let n = Needle::new(&stamp).unwrap();
        let c = Matcher::new().candidates(&g, &n, None, 0.95, 8);
        let mut at: Vec<(u32, u32)> = c.iter().map(|h| (h.rect.x, h.rect.y)).collect();
        at.sort();
        assert_eq!(at, vec![(20, 20), (120, 140), (200, 30)]);
        assert!(c.windows(2).all(|p| p[0].score >= p[1].score));
        assert_eq!(Matcher::new().candidates(&g, &n, None, 0.95, 2).len(), 2);
        // Nothing reaches the score: the best place is still reported.
        assert_eq!(Matcher::new().candidates(&screen(320, 180, 8), &n, None, 0.999, 8).len(), 1);
    }

    #[test]
    fn searching_an_area_gives_full_picture_coordinates() {
        let g = screen(640, 360, 3);
        let r = Rect { x: 410, y: 222, w: 70, h: 34 };
        let n = Needle::new(&g.crop(r).unwrap()).unwrap();
        let area = Rect { x: 380, y: 200, w: 160, h: 100 };
        let hit = Matcher::new().best(&g, &n, Some(area)).unwrap();
        assert_eq!(hit.rect, r);
        // An area that does not contain it must not report it.
        let hit = Matcher::new().best(&g, &n, Some(Rect { x: 0, y: 0, w: 160, h: 100 })).unwrap();
        assert!(hit.score < 0.9);
    }

    #[test]
    fn refuses_what_cannot_work() {
        let flat = Gray { width: 40, height: 20, px: vec![128; 800] };
        assert_eq!(Needle::new(&flat).err(), Some(NeedleError::TooPlain));
        let tiny = screen(5, 5, 1);
        assert_eq!(Needle::new(&tiny).err(), Some(NeedleError::TooSmall));
        let n = Needle::new(&screen(60, 60, 4)).unwrap();
        assert!(Matcher::new().best(&screen(50, 100, 4), &n, None).is_none()); // bigger than the picture
        assert!(Matcher::new().best(&screen(100, 100, 4), &n, Some(Rect { x: 90, y: 0, w: 60, h: 60 })).is_none()); // area outside
    }

    #[test]
    fn a_plain_screen_never_matches() {
        let n = Needle::new(&screen(60, 40, 4)).unwrap();
        let flat = Gray { width: 300, height: 200, px: vec![90; 60000] };
        assert!(Matcher::new().best(&flat, &n, None).is_none());
    }

    #[test]
    fn fft_sizes_are_smooth_and_even() {
        assert_eq!(smooth(720), 720);
        assert_eq!(smooth(721), 729);
        assert_eq!(even_smooth(721), 750);
        assert_eq!(even_smooth(1281), 1296);
    }
}
