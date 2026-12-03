//! Points and areas on the screen, measured from its edges or its middle in work-size units (the
//! shorter side of the screen is 720). That keeps them right on wider or narrower screens.

use crate::frame::Rect;
use crate::scale::WorkSize;
use crate::yaml::{Kind, Node};

/// A message about one line of a file.
pub type LineError = (usize, String);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    /// From the left or top edge.
    Start(f64),
    /// From the right or bottom edge.
    End(f64),
    /// From the middle.
    Mid(f64),
}

impl Axis {
    /// The position of something `len` long on a side of `size`.
    fn at(self, size: f64, len: f64) -> f64 {
        match self {
            Axis::Start(v) => v,
            Axis::End(v) => size - v - len,
            Axis::Mid(v) => size / 2.0 + v - len / 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: Axis,
    pub y: Axis,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: Axis,
    pub y: Axis,
    pub w: f64,
    pub h: f64,
}

/// One thing, or a list of them (which may hold lists again).
#[derive(Clone, Debug, PartialEq)]
pub enum Slots<T> {
    One(T),
    Many(Vec<Slots<T>>),
}

/// The names for the three ways to measure along one side.
type Ways = &'static [(&'static str, fn(f64) -> Axis)];
const X: Ways = &[("left", Axis::Start), ("right", Axis::End), ("center", Axis::Mid)];
const Y: Ways = &[("top", Axis::Start), ("bottom", Axis::End), ("middle", Axis::Mid)];

fn axis(n: &Node, names: Ways) -> Result<Axis, LineError> {
    let mut found = None;
    for (name, make) in names {
        if let Some(v) = n.get(name) {
            let v = v.as_num().ok_or((v.line, format!("'{name}' must be a number.")))?;
            if found.replace(make(v)).is_some() {
                let all: Vec<&str> = names.iter().map(|x| x.0).collect();
                return Err((n.line, format!("Use only one of {}.", all.join(", "))));
            }
        }
    }
    let all: Vec<&str> = names.iter().map(|x| x.0).collect();
    found.ok_or((n.line, format!("One of {} is missing.", all.join(", "))))
}

/// `[1, 2]` style positions: only numbers inside.
fn numbers(n: &Node) -> Option<Vec<f64>> {
    let v: Vec<f64> = n.items().iter().map_while(|x| x.as_num()).collect();
    (!v.is_empty() && v.len() == n.items().len()).then_some(v)
}

fn only(n: &Node, allowed: &[&str]) -> Result<(), LineError> {
    match n.entries().iter().find(|e| !allowed.contains(&e.key.as_str())) {
        Some(e) => Err((e.line, format!("'{}' does not belong here. Possible: {}.", e.key, allowed.join(", ")))),
        None => Ok(()),
    }
}

impl Point {
    pub fn parse(n: &Node) -> Result<Point, LineError> {
        if let Some(v) = numbers(n) {
            return match v[..] {
                [x, y] => Ok(Point { x: Axis::Start(x), y: Axis::Start(y) }),
                _ => Err((n.line, "A point needs two numbers, like [640, 360].".into())),
            };
        }
        only(n, &["left", "right", "center", "top", "bottom", "middle"])?;
        Ok(Point { x: axis(n, X)?, y: axis(n, Y)? })
    }

    /// Position in the work size.
    pub fn at(&self, size: &WorkSize) -> (f64, f64) {
        (self.x.at(size.width as f64, 0.0), self.y.at(size.height as f64, 0.0))
    }
}

impl Area {
    pub fn parse(n: &Node) -> Result<Area, LineError> {
        let area = if let Some(v) = numbers(n) {
            match v[..] {
                [x, y, w, h] => Area { x: Axis::Start(x), y: Axis::Start(y), w, h },
                _ => return Err((n.line, "An area needs four numbers: [left, top, width, height].".into())),
            }
        } else {
            only(n, &["left", "right", "center", "top", "bottom", "middle", "width", "height"])?;
            let side = |key: &str| match n.get(key) {
                Some(v) => v.as_num().ok_or((v.line, format!("'{key}' must be a number."))),
                None => Err((n.line, format!("'{key}' is missing."))),
            };
            Area { x: axis(n, X)?, y: axis(n, Y)?, w: side("width")?, h: side("height")? }
        };
        if area.w < 1.0 || area.h < 1.0 { Err((n.line, "Width and height must be at least 1.".into())) } else { Ok(area) }
    }

    /// The part of the work-size picture this covers. Cut off at its edges, never empty.
    pub fn rect(&self, size: &WorkSize) -> Rect {
        let side = |axis: Axis, len: f64, max: u32| {
            let from = axis.at(max as f64, len);
            let lo = from.round().clamp(0.0, max as f64 - 1.0) as u32;
            let hi = (from + len).round().clamp(lo as f64 + 1.0, max as f64) as u32;
            (lo, hi - lo)
        };
        let (x, w) = side(self.x, self.w, size.width);
        let (y, h) = side(self.y, self.h, size.height);
        Rect { x, y, w, h }
    }
}

impl<T> Slots<T> {
    pub fn parse(n: &Node, one: fn(&Node) -> Result<T, LineError>) -> Result<Slots<T>, LineError> {
        match &n.kind {
            Kind::Seq(v) if numbers(n).is_none() => {
                if v.is_empty() {
                    return Err((n.line, "This list is empty.".into()));
                }
                let items = v.iter().map(|x| Slots::parse(x, one)).collect::<Result<Vec<_>, _>>()?;
                let depth = items[0].shape().len();
                match v.iter().zip(&items).find(|(_, i)| i.shape().len() != depth) {
                    Some((node, _)) => Err((node.line, "All items of a list must be of the same kind.".into())),
                    None => Ok(Slots::Many(items)),
                }
            }
            _ => one(n).map(Slots::One),
        }
    }

    /// How many items each level of lists has: `[]` for one thing, `[3, 3]` for 3 lists of 3.
    pub fn shape(&self) -> Vec<usize> {
        match self {
            Slots::One(_) => vec![],
            Slots::Many(v) => std::iter::once(v.len()).chain(v[0].shape()).collect(),
        }
    }

    /// Counts from 1, like people do.
    pub fn get(&self, index: &[i64]) -> Option<&T> {
        match (self, index) {
            (Slots::One(t), []) => Some(t),
            (Slots::Many(v), [first, rest @ ..]) => v.get(usize::try_from(*first - 1).ok()?)?.get(rest),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::parse;

    fn area(src: &str) -> Result<Area, LineError> {
        Area::parse(&parse(src).unwrap())
    }
    fn point(src: &str) -> Result<Point, LineError> {
        Point::parse(&parse(src).unwrap())
    }

    #[test]
    fn points_follow_their_edge() {
        let (normal, wide) = (WorkSize::for_screen(1920, 1080), WorkSize::for_screen(2480, 1116));
        assert_eq!((wide.width, wide.height), (1600, 720));
        let p = point("{ right: 160, bottom: 110 }").unwrap();
        assert_eq!(p.at(&normal), (1120.0, 610.0));
        assert_eq!(p.at(&wide), (1440.0, 610.0));
        let p = point("{ center: -20, middle: 5 }").unwrap();
        assert_eq!(p.at(&normal), (620.0, 365.0));
        assert_eq!(p.at(&wide), (780.0, 365.0));
        assert_eq!(point("[640, 360]").unwrap().at(&wide), (640.0, 360.0));
    }

    #[test]
    fn areas_measure_from_their_own_edge() {
        let s = WorkSize::for_screen(1920, 1080);
        assert_eq!(area("{ left: 10, top: 20, width: 30, height: 40 }").unwrap().rect(&s), Rect { x: 10, y: 20, w: 30, h: 40 });
        assert_eq!(area("{ right: 10, bottom: 20, width: 30, height: 40 }").unwrap().rect(&s), Rect { x: 1240, y: 660, w: 30, h: 40 });
        assert_eq!(area("{ center: 0, middle: 0, width: 100, height: 20 }").unwrap().rect(&s), Rect { x: 590, y: 350, w: 100, h: 20 });
        assert_eq!(area("[1, 2, 3, 4]").unwrap().rect(&s), Rect { x: 1, y: 2, w: 3, h: 4 });
    }

    #[test]
    fn areas_never_leave_the_picture() {
        let s = WorkSize::for_screen(1920, 1080);
        assert_eq!(area("[-50, 700, 100, 100]").unwrap().rect(&s), Rect { x: 0, y: 700, w: 50, h: 20 });
        let r = area("[5000, 5000, 10, 10]").unwrap().rect(&s);
        assert!(r.x + r.w <= 1280 && r.y + r.h <= 720 && r.w >= 1 && r.h >= 1);
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(point("{ left: 1 }").unwrap_err().1.contains("top, bottom, middle is missing"));
        assert!(point("{ left: 1, right: 2, top: 3 }").unwrap_err().1.contains("only one of left, right, center"));
        assert!(point("{ left: a, top: 3 }").unwrap_err().1.contains("'left' must be a number"));
        assert!(point("{ lefft: 1, top: 3 }").unwrap_err().1.contains("'lefft' does not belong here"));
        assert!(point("[1, 2, 3]").unwrap_err().1.contains("two numbers"));
        assert!(area("{ left: 1, top: 1, width: 5 }").unwrap_err().1.contains("'height' is missing"));
        assert!(area("[1, 2]").unwrap_err().1.contains("four numbers"));
        assert!(area("[1, 2, 0, 5]").unwrap_err().1.contains("at least 1"));
    }

    #[test]
    fn lists_count_from_one() {
        let parse_points = |src: &str| Slots::parse(&parse(src).unwrap(), Point::parse);
        let one = parse_points("[5, 6]").unwrap();
        assert_eq!((one.shape(), one.get(&[]).is_some(), one.get(&[1]).is_some()), (vec![], true, false));
        let grid = parse_points("[[[1, 1], [2, 2]], [[3, 3], [4, 4]]]").unwrap();
        assert_eq!(grid.shape(), [2, 2]);
        assert_eq!(grid.get(&[2, 1]), Some(&Point { x: Axis::Start(3.0), y: Axis::Start(3.0) }));
        for wrong in [&[][..], &[1], &[0, 1], &[3, 1], &[1, -1], &[1, 1, 1]] {
            assert!(grid.get(wrong).is_none(), "{wrong:?}");
        }
        assert!(parse_points("[]").unwrap_err().1.contains("empty"));
        assert!(parse_points("[[1, 2], [[1, 2], [3, 4]]]").unwrap_err().1.contains("same kind"));
    }
}
