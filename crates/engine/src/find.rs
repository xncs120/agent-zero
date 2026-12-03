//! Loading, cutting out and finding images.

use crate::frame::{Frame, Gray, Layout, Rect};
use crate::matcher::{Hit, Matcher, Needle, NeedleError};
use crate::scale::{WorkSize, resize_rgba};
use std::path::Path;

#[derive(Debug)]
pub enum PictureError {
    File(String),
    Picture(String),
    Needle(NeedleError),
    /// The box does not lie inside the screenshot.
    BadBox,
}

impl std::fmt::Display for PictureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PictureError::File(m) | PictureError::Picture(m) => f.write_str(m),
            PictureError::Needle(e) => e.fmt(f),
            PictureError::BadBox => f.write_str("The box is outside the screenshot."),
        }
    }
}
impl From<NeedleError> for PictureError {
    fn from(e: NeedleError) -> Self {
        PictureError::Needle(e)
    }
}

/// Packed RGBA plus its width and height.
pub type Rgba = (Vec<u8>, u32, u32);

pub fn load_rgba(path: &Path) -> Result<Rgba, PictureError> {
    let bytes = std::fs::read(path).map_err(|e| PictureError::File(format!("Can't read {}: {e}", path.display())))?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| PictureError::Picture(format!("{} is not a readable PNG: {e}", path.display())))?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Ok((img.into_raw(), w, h))
}

pub fn save_rgba(path: &Path, data: &[u8], width: u32, height: u32) -> Result<(), PictureError> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ExtendedColorType, ImageEncoder};
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub)
        .write_image(data, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| PictureError::Picture(format!("Can't encode the picture: {e}")))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| PictureError::File(format!("Can't create {}: {e}", dir.display())))?;
    }
    // Write to a temporary name first, so a reader never sees half a picture.
    let tmp = path.with_extension("png.part");
    std::fs::write(&tmp, &out)
        .and_then(|_| std::fs::rename(&tmp, path))
        .map_err(|e| PictureError::File(format!("Can't write {}: {e}", path.display())))
}

/// Cuts `rect` (in screenshot pixels) out of a saved screenshot and stores it at the work size.
/// Returns the stored picture's width and height.
pub fn save_crop(shot: &Path, rect: Rect, out: &Path) -> Result<(u32, u32), PictureError> {
    let (rgba, w, h) = load_rgba(shot)?;
    let fits = |start: u32, len: u32, max: u32| len > 0 && start.checked_add(len).is_some_and(|end| end <= max);
    if !fits(rect.x, rect.w, w) || !fits(rect.y, rect.h, h) {
        return Err(PictureError::BadBox);
    }
    let size = WorkSize::for_screen(w, h);
    let work = resize_rgba(&rgba, w, h, size.width, size.height);
    let r = size.rect_from_screen(rect);
    let mut cut = Vec::with_capacity((r.w * r.h * 4) as usize);
    for y in r.y..r.y + r.h {
        let from = ((y * size.width + r.x) * 4) as usize;
        cut.extend_from_slice(&work[from..from + (r.w * 4) as usize]);
    }
    Target::from_rgba(&cut, r.w, r.h)?; // refuse plain or tiny areas before saving them
    save_rgba(out, &cut, r.w, r.h)?;
    Ok((r.w, r.h))
}

/// An image to look for: its pattern of light and dark, plus its colours.
pub struct Target {
    needle: Needle,
    colours: Colours,
}

impl Target {
    /// Loads an image saved by [`save_crop`].
    pub fn load(path: &Path) -> Result<Target, PictureError> {
        let (rgba, w, h) = load_rgba(path)?;
        Target::from_rgba(&rgba, w, h)
    }

    fn from_rgba(rgba: &[u8], w: u32, h: u32) -> Result<Target, PictureError> {
        let frame = Frame::new(rgba, w, h, w as usize * 4, Layout::Rgba).ok_or(PictureError::BadBox)?;
        let colours = Colours::of(&frame, 0.0, 0.0, w as f64, h as f64);
        Ok(Target { needle: Needle::new(&frame.to_gray())?, colours })
    }
}

/// Average colours of a grid of cells. Cheap to compute straight from a full-size screenshot.
struct Colours([[f32; 3]; GRID * GRID]);
const GRID: usize = 4;

impl Colours {
    fn of(f: &Frame, x: f64, y: f64, w: f64, h: f64) -> Colours {
        let edge = |from: f64, len: f64, i: usize, max: u32| ((from + len * i as f64 / GRID as f64).round().max(0.0) as usize).min(max as usize);
        let (r, b) = if f.layout == Layout::Rgba { (0, 2) } else { (2, 0) };
        let mut out = [[0f32; 3]; GRID * GRID];
        for (i, cell) in out.iter_mut().enumerate() {
            let (cx, cy) = (i % GRID, i / GRID);
            let (x0, x1) = (edge(x, w, cx, f.width), edge(x, w, cx + 1, f.width));
            let (y0, y1) = (edge(y, h, cy, f.height), edge(y, h, cy + 1, f.height));
            let mut sum = [0u64; 3];
            for row in y0..y1 {
                for p in f.data[row * f.stride + x0 * 4..row * f.stride + x1 * 4].as_chunks::<4>().0 {
                    sum[0] += p[r] as u64;
                    sum[1] += p[1] as u64;
                    sum[2] += p[b] as u64;
                }
            }
            let n = ((x1 - x0) * (y1 - y0)).max(1) as f32;
            *cell = sum.map(|s| s as f32 / n);
        }
        Colours(out)
    }

    /// 1.0 when the colours are the same, 0.0 when black meets white.
    fn likeness(&self, other: &Colours) -> f32 {
        let total: f32 = self.0.iter().zip(&other.0).flat_map(|(a, b)| a.iter().zip(b).map(|(p, q)| (p - q).abs())).sum();
        1.0 - total / (self.0.len() * 3) as f32 / 255.0
    }
}

/// A match, in real screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// How well the pattern of light and dark fits: 1.0 is perfect.
    pub score: f32,
    /// How well the colours fit: 1.0 is perfect.
    pub colour: f32,
    pub rect: Rect,
    /// Middle of the match: where to tap.
    pub x: f64,
    pub y: f64,
}

/// Matches below these are not trusted enough to tap.
pub const MIN_SCORE: f32 = 0.80;
pub const MIN_COLOUR: f32 = 0.85;

impl Found {
    pub fn is_sure(&self) -> bool {
        self.passes(MIN_SCORE, MIN_COLOUR)
    }

    pub fn passes(&self, min_score: f32, min_colour: f32) -> bool {
        self.score >= min_score && self.colour >= min_colour
    }
}

/// One screenshot, prepared for searching.
pub struct Look<'a> {
    frame: Frame<'a>,
    gray: &'a Gray,
    size: WorkSize,
}

impl<'a> Look<'a> {
    /// `gray` and `size` come from [`Frame::to_work`] of the same frame.
    pub fn new(frame: Frame<'a>, gray: &'a Gray, size: WorkSize) -> Look<'a> {
        Look { frame, gray, size }
    }

    /// Promising places, best first, at most `max`. The best place is included even when it is
    /// poor. `area` is in the work size and grows when the image would not fit.
    pub fn find(&self, target: &Target, matcher: &mut Matcher, area: Option<Rect>, min_score: f32, max: usize) -> Vec<Found> {
        let (nw, nh) = target.needle.size();
        let area = area.map(|r| grow(r, nw as u32, nh as u32, self.gray));
        // Same-shaped buttons in different colours get the same pattern score, so compare the
        // colours of every promising place too and put the best overall first.
        let mut places: Vec<Found> = matcher
            .candidates(self.gray, &target.needle, area, min_score, max)
            .into_iter()
            .map(|hit: Hit| {
                let r = hit.rect;
                let (x0, y0) = self.size.to_screen(r.x as f64, r.y as f64);
                let (x1, y1) = self.size.to_screen((r.x + r.w) as f64, (r.y + r.h) as f64);
                Found {
                    score: hit.score,
                    colour: Colours::of(&self.frame, x0, y0, x1 - x0, y1 - y0).likeness(&target.colours),
                    rect: Rect { x: x0.round() as u32, y: y0.round() as u32, w: (x1 - x0).round() as u32, h: (y1 - y0).round() as u32 },
                    x: (x0 + x1) / 2.0,
                    y: (y0 + y1) / 2.0,
                }
            })
            .collect();
        places.sort_by(|a, b| (b.score + b.colour).total_cmp(&(a.score + a.colour)));
        places
    }
}

/// Makes an area big enough to hold the image, with two pixels to spare, inside the picture.
fn grow(r: Rect, w: u32, h: u32, pic: &Gray) -> Rect {
    let side = |from: u32, len: u32, need: u32, max: u32| {
        let len = len.max(need + 4).min(max);
        let extra = len.saturating_sub(len.min(max - from.min(max)));
        (from.saturating_sub(extra), len)
    };
    let (x, w) = side(r.x, r.w, w, pic.width as u32);
    let (y, h) = side(r.y, r.h, h, pic.height as u32);
    Rect { x, y, w, h }
}

/// How much of the screen looks different, from 0.0 to 1.0.
pub fn changed_fraction(a: &Gray, b: &Gray) -> f64 {
    if (a.width, a.height) != (b.width, b.height) || a.px.is_empty() {
        return 1.0;
    }
    let n = a.px.iter().zip(&b.px).filter(|(p, q)| p.abs_diff(**q) > 25).count();
    n as f64 / a.px.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A colourful fake game screen of any size, drawn in relative units so that the same "screen"
    /// can be rendered at several resolutions.
    fn draw(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![255u8; (w * h * 4) as usize];
        let k = w.min(h) as f64 / 1080.0;
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f64 / k, y as f64 / k);
                let i = ((y * w + x) * 4) as usize;
                let mut c = [(u / 12.0) as u8, (v / 9.0) as u8, ((u + v) / 20.0) as u8];
                // A grid of different-looking "buttons".
                let (gx, gy) = ((u / 240.0) as u64, (v / 135.0) as u64);
                let (lx, ly) = (u % 240.0, v % 135.0);
                if (30.0..210.0).contains(&lx) && (30.0..105.0).contains(&ly) {
                    let seed = gx * 7919 + gy * 104729 + 13;
                    c = [(seed * 31 % 200) as u8 + 30, (seed * 17 % 200) as u8 + 30, (seed * 11 % 200) as u8 + 30];
                    let stripe = ((lx / (6.0 + (seed % 9) as f64)) as u64 + (ly / (5.0 + (seed % 7) as f64)) as u64) % 2;
                    if stripe == 0 && (60.0..180.0).contains(&lx) && (45.0..90.0).contains(&ly) {
                        c = [250, 250, 245];
                    }
                }
                out[i..i + 3].copy_from_slice(&c);
            }
        }
        out
    }
    fn best(f: Frame, target: &Target) -> Found {
        let (gray, size) = f.to_work();
        Look::new(f, &gray, size).find(target, &mut Matcher::new(), None, MIN_SCORE, 12)[0]
    }
    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agent-zero-engine-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_image_cut_at_one_resolution_is_found_at_others() {
        let d = dir("res");
        let (w, h) = (1920, 1080);
        save_rgba(&d.join("shot.png"), &draw(w, h), w, h).unwrap();
        // the "button" in column 5, row 3
        let rect = Rect { x: 5 * 240 + 30, y: 3 * 135 + 30, w: 180, h: 75 };
        assert_eq!(save_crop(&d.join("shot.png"), rect, &d.join("a.png")).unwrap(), (120, 50));
        let target = Target::load(&d.join("a.png")).unwrap();
        for (w, h) in [(1920u32, 1080u32), (1280, 720), (2560, 1440), (3840, 2160), (1600, 900), (1366, 768)] {
            let img = draw(w, h);
            let f = Frame::new(&img, w, h, w as usize * 4, Layout::Rgba).unwrap();
            let hit = best(f, &target);
            let k = h as f64 / 1080.0;
            let (cx, cy) = ((rect.x as f64 + 90.0) * k, (rect.y as f64 + 37.5) * k);
            assert!(hit.is_sure() && hit.score > 0.85, "{w}x{h}: {hit:?}");
            assert!((hit.x - cx).abs() < 4.0 * k.max(1.0) && (hit.y - cy).abs() < 4.0 * k.max(1.0), "{w}x{h}: {hit:?} wanted {cx},{cy}");
        }
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_greyed_out_copy_is_told_apart_by_colour() {
        let d = dir("colour");
        let (w, h) = (1280, 720);
        let img = draw(w, h);
        save_rgba(&d.join("shot.png"), &img, w, h).unwrap();
        let rect = Rect { x: 340, y: 110, w: 120, h: 50 };
        save_crop(&d.join("shot.png"), rect, &d.join("a.png")).unwrap();
        let target = Target::load(&d.join("a.png")).unwrap();
        // Half as bright everywhere, like a disabled button: the pattern still fits perfectly.
        let grey: Vec<u8> = img
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let g = ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 8) as u8;
                [g, g, g, 255]
            })
            .collect();
        let find = |img: &[u8]| best(Frame::new(img, w, h, w as usize * 4, Layout::Rgba).unwrap(), &target);
        let ok = find(&img);
        assert!(ok.is_sure() && ok.colour > 0.99, "{ok:?}");
        let off = find(&grey);
        assert!(off.score > 0.8 && !off.is_sure(), "{off:?}");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn warns_when_something_else_looks_the_same() {
        let d = dir("twin");
        let (w, h) = (1280u32, 720u32);
        let mut img = draw(w, h);
        // Copy one button over another.
        for y in 0..50usize {
            let from = ((110 + y) * w as usize + 340) * 4;
            let row = img[from..from + 480].to_vec();
            let to = ((470 + y) * w as usize + 820) * 4;
            img[to..to + 480].copy_from_slice(&row);
        }
        save_rgba(&d.join("shot.png"), &img, w, h).unwrap();
        save_crop(&d.join("shot.png"), Rect { x: 340, y: 110, w: 120, h: 50 }, &d.join("a.png")).unwrap();
        let target = Target::load(&d.join("a.png")).unwrap();
        let frame = Frame::new(&img, w, h, w as usize * 4, Layout::Rgba).unwrap();
        let (gray, size) = frame.to_work();
        let look = Look::new(frame, &gray, size);
        let all = look.find(&target, &mut Matcher::new(), None, MIN_SCORE, 12);
        assert!(all[1].score > 0.95 && all[1].colour > 0.95, "{all:?}");
        // Looking only near one of them finds only that one.
        for (x, y) in [(340, 110), (820, 470)] {
            let near = look.find(&target, &mut Matcher::new(), Some(Rect { x: x - 20, y: y - 20, w: 160, h: 90 }), MIN_SCORE, 12);
            assert_eq!((near.len(), near[0].rect.x, near[0].rect.y), (1, x, y));
        }
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn colours_do_not_depend_on_byte_order() {
        let rgba = draw(64, 48);
        let bgra: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        let c = |d: &[u8], l| Colours::of(&Frame::new(d, 64, 48, 256, l).unwrap(), 3.0, 5.0, 40.0, 30.0);
        assert_eq!(c(&rgba, Layout::Rgba).0, c(&bgra, Layout::Bgra).0);
        assert_eq!(c(&rgba, Layout::Rgba).likeness(&c(&bgra, Layout::Bgra)), 1.0);
    }

    #[test]
    fn png_round_trip_keeps_every_pixel() {
        let d = dir("png");
        let img = draw(97, 61);
        save_rgba(&d.join("x.png"), &img, 97, 61).unwrap();
        assert_eq!(load_rgba(&d.join("x.png")).unwrap(), (img, 97, 61));
        assert!(!d.join("x.png.part").exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn crop_refuses_bad_boxes_and_plain_areas() {
        let d = dir("bad");
        save_rgba(&d.join("shot.png"), &vec![90u8; 400 * 300 * 4], 400, 300).unwrap();
        let cut = |x, y, w, h| save_crop(&d.join("shot.png"), Rect { x, y, w, h }, &d.join("o.png"));
        assert!(matches!(cut(390, 0, 20, 20), Err(PictureError::BadBox)));
        assert!(matches!(cut(0, 0, 0, 20), Err(PictureError::BadBox)));
        assert!(matches!(cut(u32::MAX, 0, 5, 5), Err(PictureError::BadBox)));
        assert!(matches!(cut(10, 10, 100, 100), Err(PictureError::Needle(NeedleError::TooPlain))));
        assert!(!d.join("o.png").exists(), "a refused crop must not be saved");
        assert!(matches!(load_rgba(&d.join("missing.png")), Err(PictureError::File(_))));
        std::fs::write(d.join("junk.png"), b"not a png").unwrap();
        assert!(matches!(load_rgba(&d.join("junk.png")), Err(PictureError::Picture(_))));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_small_area_grows_to_fit_the_image() {
        let pic = Gray { width: 200, height: 100, px: vec![0; 20000] };
        assert_eq!(grow(Rect { x: 50, y: 20, w: 80, h: 60 }, 30, 20, &pic), Rect { x: 50, y: 20, w: 80, h: 60 });
        assert_eq!(grow(Rect { x: 50, y: 20, w: 5, h: 5 }, 30, 20, &pic), Rect { x: 50, y: 20, w: 34, h: 24 });
        assert_eq!(grow(Rect { x: 195, y: 95, w: 5, h: 5 }, 30, 20, &pic), Rect { x: 166, y: 76, w: 34, h: 24 });
        assert_eq!(grow(Rect { x: 0, y: 0, w: 5, h: 5 }, 900, 900, &pic), Rect { x: 0, y: 0, w: 200, h: 100 });
    }

    #[test]
    fn change_is_measured() {
        let a = Gray { width: 10, height: 10, px: vec![50; 100] };
        let mut b = a.clone();
        assert_eq!(changed_fraction(&a, &b), 0.0);
        b.px[..25].fill(200);
        b.px[25..50].fill(60); // too small a difference to count
        assert_eq!(changed_fraction(&a, &b), 0.25);
        assert_eq!(changed_fraction(&a, &Gray { width: 5, height: 20, px: vec![50; 100] }), 1.0);
    }
}
