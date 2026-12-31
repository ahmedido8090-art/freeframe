#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn shrink(&self, g: i32) -> Rect {
        Rect::new(self.x + g, self.y + g, (self.w - 2 * g).max(1), (self.h - 2 * g).max(1))
    }
}

/// Splits `len` into `n` pieces separated by `gap`, returning (offset, size).
fn split(len: i32, n: i32, gap: i32) -> Vec<(i32, i32)> {
    let usable = len - gap * (n - 1);
    (0..n)
        .map(|i| {
            let start = usable * i / n;
            let end = usable * (i + 1) / n;
            (start + gap * i, end - start)
        })
        .collect()
}

pub fn tile(kind: &str, n: usize, area: Rect, gap: i32) -> Vec<Rect> {
    if n == 0 {
        return vec![];
    }
    let a = area.shrink(gap);
    let n = n as i32;
    let columns = |a: Rect, n| split(a.w, n, gap).into_iter().map(|(o, s)| Rect::new(a.x + o, a.y, s, a.h)).collect::<Vec<_>>();
    let rows = |a: Rect, n| split(a.h, n, gap).into_iter().map(|(o, s)| Rect::new(a.x, a.y + o, a.w, s)).collect::<Vec<_>>();
    match kind {
        "columns" => columns(a, n),
        "rows" => rows(a, n),
        // each new window takes half of what is left, turning every time
        "dwindle" => {
            let mut rest = a;
            let mut out = vec![];
            for _ in 1..n {
                let halves = if rest.w >= rest.h { columns(rest, 2) } else { rows(rest, 2) };
                out.push(halves[0]);
                rest = halves[1];
            }
            out.push(rest);
            out
        }
        "main" if n > 1 => {
            let main_w = (a.w - gap) * 6 / 10;
            let mut out = vec![Rect::new(a.x, a.y, main_w, a.h)];
            out.extend(rows(Rect::new(a.x + main_w + gap, a.y, a.w - main_w - gap, a.h), n - 1));
            out
        }
        _ => {
            let cols = (n as f64).sqrt().ceil() as i32;
            let lines = (n + cols - 1) / cols;
            let mut out = vec![];
            for (row, r) in rows(a, lines).into_iter().enumerate() {
                let in_row = (n - row as i32 * cols).min(cols);
                out.extend(columns(r, in_row));
            }
            out
        }
    }
}

/// Narrowest a scrolling column gets, in pixels, on any screen that has the room.
pub const MIN_COLUMN: i32 = 480;

/// Widths in percent for two columns sharing a screen `area_w` wide, after one
/// was dragged to `wanted`. Neither goes below the narrowest column.
pub fn share(wanted: i32, area_w: i32, gap: i32) -> (u8, u8) {
    let room = (area_w - gap).max(1);
    let least = (((MIN_COLUMN + gap) * 100 + room - 1) / room).clamp(25, 50);
    let mine = wanted.clamp(least, 100 - least);
    (mine as u8, (100 - mine) as u8)
}

/// How much of the column off each side of the screen stays in view.
pub const PEEK: i32 = 24;

/// The part of the screen whole columns live in. With `peek`, a strip is left on
/// both sides so the neighbouring columns show and can be clicked.
pub fn column_area(area: Rect, peek: bool) -> Rect {
    let side = if peek { PEEK } else { 0 };
    Rect::new(area.x + side, area.y, area.w - 2 * side, area.h)
}

/// Which column takes over when the focused one goes: the nearest one that was
/// to its left, otherwise the nearest to its right.
pub fn successor(before: &[isize], gone: isize, now: &[isize]) -> Option<isize> {
    let at = before.iter().position(|&i| i == gone)?;
    before[..at].iter().rev().chain(&before[at + 1..]).copied().find(|i| now.contains(i))
}

/// A row of columns that may be wider than the screen. Widths are percentages.
/// Returns where each column goes and the scroll position, moved only as far as
/// needed to show the focused column whole. `keep` is where the focused column is
/// on screen now; it stays there when columns beside it come and go.
pub fn ribbon(widths: &[u8], focus: usize, area: Rect, gap: i32, offset: i32, keep: Option<i32>) -> (Vec<Rect>, i32) {
    if widths.is_empty() {
        return (vec![], 0);
    }
    let a = area.shrink(gap);
    let mut at = 0;
    let spans: Vec<(i32, i32)> = widths
        .iter()
        .map(|&p| {
            let w = ((a.w + gap) * p as i32 / 100 - gap).max(MIN_COLUMN).min(a.w);
            let start = at;
            at += w + gap;
            (start, w)
        })
        .collect();
    let total = at - gap;
    let (start, w) = spans[focus.min(spans.len() - 1)];
    let offset = keep.map_or(offset, |x| start - (x - a.x));
    let offset = offset.min(start).max(start + w - a.w).min(total - a.w).max(0);
    (spans.into_iter().map(|(s, w)| Rect::new(a.x + s - offset, a.y, w, a.h)).collect(), offset)
}

/// Index of the closest rectangle lying in a direction ("left", "right", "up", "down").
pub fn neighbor(from: Rect, others: &[Rect], dir: &str) -> Option<usize> {
    let center = |r: &Rect| (r.x + r.w / 2, r.y + r.h / 2);
    let (fx, fy) = center(&from);
    others
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (x, y) = center(r);
            let (dx, dy) = (x - fx, y - fy);
            let (ahead, side) = match dir {
                "left" => (-dx, dy),
                "right" => (dx, dy),
                "up" => (-dy, dx),
                _ => (dy, dx),
            };
            (ahead > 0 && ahead * 2 >= side.abs()).then(|| (i, ahead + side.abs() * 2))
        })
        .min_by_key(|&(_, score)| score)
        .map(|(i, _)| i)
}

/// Sticks the edges of a moved window to screen edges and other windows.
pub fn magnet(r: Rect, area: Rect, others: &[Rect], dist: i32, gap: i32) -> Rect {
    let mut xs = vec![area.x + gap, area.right() - r.w - gap];
    let mut ys = vec![area.y + gap, area.bottom() - r.h - gap];
    for o in others {
        // only windows that are beside each other on the other axis attract
        if r.y < o.bottom() + dist && o.y < r.bottom() + dist {
            xs.extend([o.right() + gap, o.x - r.w - gap, o.x, o.right() - r.w]);
        }
        if r.x < o.right() + dist && o.x < r.right() + dist {
            ys.extend([o.bottom() + gap, o.y - r.h - gap, o.y, o.bottom() - r.h]);
        }
    }
    let nearest = |v: i32, c: &[i32]| {
        c.iter().copied().min_by_key(|t| (t - v).abs()).filter(|t| (t - v).abs() <= dist).unwrap_or(v)
    };
    Rect::new(nearest(r.x, &xs), nearest(r.y, &ys), r.w, r.h)
}

/// Target rectangle when a dragged window is released at a screen edge.
pub fn edge_zone(cx: i32, cy: i32, area: Rect, gap: i32) -> Option<Rect> {
    const M: i32 = 6;
    const CORNER: i32 = 120;
    let left = cx <= area.x + M;
    let right = cx >= area.right() - 1 - M;
    let top = cy <= area.y + M;
    let near_top = cy <= area.y + CORNER;
    let near_bottom = cy >= area.bottom() - CORNER;
    let cols = tile("columns", 2, area, gap);
    let side = |c: Rect| {
        let q = tile("rows", 2, Rect::new(c.x, area.y + gap, c.w, area.h - 2 * gap), 0);
        let half = (c.h - gap) / 2;
        if near_top {
            Rect::new(c.x, c.y, c.w, half)
        } else if near_bottom {
            Rect::new(c.x, q[1].y + gap / 2, c.w, c.bottom() - q[1].y - gap / 2)
        } else {
            c
        }
    };
    if left {
        Some(side(cols[0]))
    } else if right {
        Some(side(cols[1]))
    } else if top {
        Some(area.shrink(gap))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_columns_always_fit_after_a_resize() {
        let area = Rect::new(0, 0, 1920, 1040);
        for wanted in [0, 25, 40, 50, 73, 100] {
            let (a, b) = share(wanted, area.w, 8);
            let (rects, offset) = ribbon(&[a, b], 0, area, 8, 0, None);
            assert_eq!(offset, 0, "{wanted}");
            assert!(rects[0].x >= area.x && rects[1].right() <= area.right(), "{wanted}");
            assert!(rects[0].w >= MIN_COLUMN && rects[1].w >= MIN_COLUMN, "{wanted}");
        }
    }
    const A: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn tiles_stay_inside_and_never_overlap() {
        for kind in ["columns", "rows", "grid", "main", "dwindle"] {
            for n in 1..=9 {
                let t = tile(kind, n, A, 8);
                assert_eq!(t.len(), n, "{kind} {n}");
                for (i, a) in t.iter().enumerate() {
                    assert!(a.x >= 0 && a.y >= 0 && a.right() <= A.w && a.bottom() <= A.h, "{kind} {n} {a:?}");
                    for b in &t[i + 1..] {
                        assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y, "{kind} {n}");
                    }
                }
            }
        }
    }

    #[test]
    fn columns_keep_their_width_and_scroll_to_the_focus() {
        let (two, o) = ribbon(&[50, 50], 1, A, 8, 0, None);
        assert_eq!(o, 0, "two halves fit");
        assert_eq!(two[1].right(), 1912);
        let (four, o) = ribbon(&[50; 4], 3, A, 8, 0, None);
        assert!(four.iter().all(|r| r.w == two[0].w), "more windows never make columns narrower");
        assert_eq!(four[3].right(), 1912);
        assert!(four[0].right() < 0);
        let (back, _) = ribbon(&[50; 4], 2, A, 8, o, None);
        assert_eq!(back[3].right(), 1912, "no scrolling while the focus is already visible");
        let (narrow, _) = ribbon(&[33], 0, Rect::new(0, 0, 1000, 700), 8, 0, None);
        assert_eq!(narrow[0].w, MIN_COLUMN);
    }

    #[test]
    fn the_focused_column_stays_put_when_one_beside_it_closes() {
        let (four, o) = ribbon(&[50; 4], 2, A, 8, 0, None);
        let (three, _) = ribbon(&[50; 3], 1, A, 8, o, Some(four[2].x));
        assert_eq!(three[1].x, four[2].x);
    }

    #[test]
    fn neighbours_peek_in_from_both_sides() {
        let view = column_area(A, true);
        let (row, _) = ribbon(&[50; 4], 2, view, 8, 0, None);
        assert_eq!(row[0].right(), PEEK, "left neighbour");
        let (row, _) = ribbon(&[50; 4], 1, view, 8, 0, None);
        assert_eq!(row[2].x, A.right() - PEEK, "right neighbour");
    }

    #[test]
    fn focus_passes_to_the_left_then_the_right() {
        assert_eq!(successor(&[1, 2, 3], 2, &[1, 3]), Some(1));
        assert_eq!(successor(&[1, 2, 3], 1, &[2, 3]), Some(2));
        assert_eq!(successor(&[1], 1, &[]), None);
    }

    #[test]
    fn magnet_snaps_near_edges_only() {
        assert_eq!(magnet(Rect::new(9, 300, 400, 300), A, &[], 14, 0).x, 0);
        assert_eq!(magnet(Rect::new(90, 300, 400, 300), A, &[], 14, 0).x, 90);
        let other = Rect::new(500, 300, 400, 300);
        assert_eq!(magnet(Rect::new(905, 320, 400, 300), A, &[other], 14, 8).x, 908);
    }

    #[test]
    fn neighbor_picks_by_direction() {
        let from = Rect::new(500, 500, 100, 100);
        let others = [Rect::new(100, 500, 100, 100), Rect::new(900, 520, 100, 100), Rect::new(500, 100, 100, 100)];
        assert_eq!(neighbor(from, &others, "left"), Some(0));
        assert_eq!(neighbor(from, &others, "right"), Some(1));
        assert_eq!(neighbor(from, &others, "up"), Some(2));
        assert_eq!(neighbor(from, &others, "down"), None);
    }

    #[test]
    fn edge_zones() {
        assert_eq!(edge_zone(900, 500, A, 0), None);
        assert_eq!(edge_zone(0, 500, A, 0), Some(Rect::new(0, 0, 960, 1040)));
        assert_eq!(edge_zone(1919, 10, A, 0), Some(Rect::new(960, 0, 960, 520)));
        assert_eq!(edge_zone(900, 0, A, 0), Some(A));
    }
}
