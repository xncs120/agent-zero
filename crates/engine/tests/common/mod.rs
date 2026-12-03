//! Builds real game folders from the sample games, with generated pictures.
#![allow(dead_code)]

pub mod world;

use engine::save_rgba;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct TempGame(pub PathBuf);

impl Drop for TempGame {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub const W: usize = 64;
pub const H: usize = 36;

/// A picture that looks different for every name: coloured blocks on a coloured ground.
pub fn texture(name: &str) -> Vec<u8> {
    let mut s = name.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) | 1;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 20) as usize
    };
    let mut colour = || [40 + next() % 200, 40 + next() % 200, 40 + next() % 200].map(|v| v as u8);
    let ground = colour();
    let mut px = vec![ground; W * H];
    let tiles: Vec<[u8; 3]> = (0..8 * 6).map(|_| colour()).collect();
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = (i % W, i / W);
        if (4..W - 4).contains(&x) && (3..H - 3).contains(&y) {
            *p = tiles[(y - 3) / 5 * 8 + (x - 4) / 7];
        }
    }
    px.into_iter().flat_map(|[r, g, b]| [r, g, b, 255]).collect()
}

/// Copies a sample game to a temporary folder and gives it its pictures.
pub fn game(name: &str) -> TempGame {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/games").join(name);
    let dir = std::env::temp_dir().join(format!("agent-zero-{}-{}-{name}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::copy(from.join("game.yaml"), dir.join("game.yaml")).unwrap();
    for f in std::fs::read_dir(from.join("scripts")).unwrap().flatten() {
        std::fs::copy(f.path(), dir.join("scripts").join(f.file_name())).unwrap();
    }
    for image in std::fs::read_to_string(from.join("images.txt")).unwrap().split_whitespace() {
        save_rgba(&dir.join("images").join(format!("{image}.png")), &texture(image), W as u32, H as u32).unwrap();
    }
    TempGame(dir)
}
