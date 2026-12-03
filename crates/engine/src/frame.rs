/// How the four bytes of a pixel are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Rgba,
    Bgra,
}

/// A borrowed screenshot. `stride` is the number of bytes from one row to the next.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pub data: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub layout: Layout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A grayscale picture, one byte per pixel, no padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub px: Vec<u8>,
}

impl<'a> Frame<'a> {
    /// Returns None when the buffer is too small for the stated size.
    pub fn new(data: &'a [u8], width: u32, height: u32, stride: usize, layout: Layout) -> Option<Self> {
        let row = width as usize * 4;
        if width == 0 || height == 0 || stride < row {
            return None;
        }
        let needed = stride * (height as usize - 1) + row;
        (data.len() >= needed).then_some(Frame { data, width, height, stride, layout })
    }

    fn row(&self, y: usize) -> &[u8] {
        &self.data[y * self.stride..][..self.width as usize * 4]
    }

    pub fn to_gray(&self) -> Gray {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut px = vec![0u8; w * h];
        // Rec. 601 weights, scaled to sum to 256.
        let (a, c) = match self.layout {
            Layout::Rgba => (77u32, 29u32),
            Layout::Bgra => (29, 77),
        };
        for (y, out) in px.chunks_exact_mut(w).enumerate() {
            for (o, p) in out.iter_mut().zip(self.row(y).as_chunks::<4>().0) {
                *o = ((p[0] as u32 * a + p[1] as u32 * 150 + p[2] as u32 * c + 128) >> 8) as u8;
            }
        }
        Gray { width: w, height: h, px }
    }

    /// Tightly packed RGBA with alpha forced to opaque.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width as usize * self.height as usize * 4);
        for y in 0..self.height as usize {
            for p in self.row(y).as_chunks::<4>().0 {
                match self.layout {
                    Layout::Rgba => out.extend_from_slice(&[p[0], p[1], p[2], 255]),
                    Layout::Bgra => out.extend_from_slice(&[p[2], p[1], p[0], 255]),
                }
            }
        }
        out
    }
}

impl Gray {
    pub fn crop(&self, r: Rect) -> Option<Gray> {
        let (x, y, w, h) = (r.x as usize, r.y as usize, r.w as usize, r.h as usize);
        if w == 0 || h == 0 || x + w > self.width || y + h > self.height {
            return None;
        }
        let mut px = Vec::with_capacity(w * h);
        for row in y..y + h {
            px.extend_from_slice(&self.px[row * self.width + x..][..w]);
        }
        Some(Gray { width: w, height: h, px })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_buffers_that_are_too_small() {
        let data = vec![0u8; 4 * 4 * 3];
        assert!(Frame::new(&data, 4, 3, 16, Layout::Rgba).is_some());
        assert!(Frame::new(&data, 4, 4, 16, Layout::Rgba).is_none());
        assert!(Frame::new(&data, 4, 3, 15, Layout::Rgba).is_none());
        assert!(Frame::new(&data, 0, 3, 16, Layout::Rgba).is_none());
    }

    #[test]
    fn last_row_needs_no_padding() {
        // 2 x 2 pixels with a 12 byte stride: 12 + 8 bytes is enough.
        assert!(Frame::new(&[0u8; 20], 2, 2, 12, Layout::Rgba).is_some());
        assert!(Frame::new(&[0u8; 19], 2, 2, 12, Layout::Rgba).is_none());
    }

    #[test]
    fn both_layouts_give_the_same_gray_and_colour() {
        let rgba = [200u8, 100, 50, 0, 10, 20, 30, 0];
        let bgra = [50u8, 100, 200, 0, 30, 20, 10, 0];
        let a = Frame::new(&rgba, 2, 1, 8, Layout::Rgba).unwrap();
        let b = Frame::new(&bgra, 2, 1, 8, Layout::Bgra).unwrap();
        assert_eq!(a.to_gray(), b.to_gray());
        assert_eq!(a.to_rgba(), b.to_rgba());
        assert_eq!(a.to_rgba(), vec![200, 100, 50, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn white_stays_white_and_black_stays_black() {
        let data = [255u8, 255, 255, 255, 0, 0, 0, 255];
        let g = Frame::new(&data, 2, 1, 8, Layout::Rgba).unwrap().to_gray();
        assert_eq!(g.px, vec![255, 0]);
    }

    #[test]
    fn stride_padding_is_skipped() {
        let mut data = vec![9u8; 2 * 12];
        data[..8].fill(255);
        data[12..20].fill(0);
        let g = Frame::new(&data, 2, 2, 12, Layout::Rgba).unwrap().to_gray();
        assert_eq!(g.px, vec![255, 255, 0, 0]);
    }
}
