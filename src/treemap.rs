//! Squarified treemap layout (Bruls, Huizing and van Wijk): splits a rectangle into tiles whose
//! areas match the sizes, keeping tiles as close to square as it can so they're easy to read.

use eframe::egui::{Rect, pos2};

/// One rectangle per size, in the same order. `sizes` must be sorted biggest first; zero sizes
/// get an empty rectangle. `total` is what the whole area stands for: when it's more than the sizes
/// add up to, the rest of the area stays empty.
pub fn layout(sizes: &[u64], total: u64, area: Rect) -> Vec<Rect> {
    let mut out = vec![Rect::NOTHING; sizes.len()];
    let total = total as f64;
    if total <= 0.0 || area.width() <= 0.0 || area.height() <= 0.0 {
        return out;
    }
    let scale = f64::from(area.width()) * f64::from(area.height()) / total;
    let areas: Vec<f64> = sizes.iter().map(|&s| s as f64 * scale).collect();
    let (mut x, mut y, mut w, mut h) = (f64::from(area.min.x), f64::from(area.min.y), f64::from(area.width()), f64::from(area.height()));
    let mut i = 0;
    let n = areas.iter().rposition(|&a| a > 0.0).map_or(0, |p| p + 1);
    while i < n {
        let short = w.min(h);
        // Grow the row while that makes its worst tile more square.
        let mut j = i + 1;
        let mut row_sum = areas[i];
        let mut best = worst(&areas[i..j], row_sum, short);
        while j < n {
            let s = row_sum + areas[j];
            let wr = worst(&areas[i..=j], s, short);
            if wr > best {
                break;
            }
            best = wr;
            row_sum = s;
            j += 1;
        }
        // Lay the row along the short side.
        let thickness = row_sum / short;
        let mut offset = 0.0;
        for k in i..j {
            let len = areas[k] / thickness;
            out[k] = if w >= h {
                Rect::from_min_max(pos2(x as f32, (y + offset) as f32), pos2((x + thickness) as f32, (y + offset + len) as f32))
            } else {
                Rect::from_min_max(pos2((x + offset) as f32, y as f32), pos2((x + offset + len) as f32, (y + thickness) as f32))
            };
            offset += len;
        }
        if w >= h {
            x += thickness;
            w -= thickness;
        } else {
            y += thickness;
            h -= thickness;
        }
        i = j;
    }
    out
}

/// The worst aspect ratio in a row of tiles laid along a side of length `side`.
fn worst(row: &[f64], sum: f64, side: f64) -> f64 {
    let (min, max) = row.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &a| (lo.min(a), hi.max(a)));
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max / sum2).max(sum2 / (s2 * min))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_area_in_proportion() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 400.0));
        let sizes = [600, 600, 400, 200, 200, 100, 50, 0];
        let rects = layout(&sizes, 2150, area);
        let total: f32 = rects.iter().filter(|r| r.is_positive()).map(|r| r.area()).sum();
        assert!((total - area.area()).abs() < 1.0, "{total}");
        let per_unit = area.area() / 2150.0;
        for (s, r) in sizes.iter().zip(&rects) {
            if *s == 0 {
                assert!(!r.is_positive());
            } else {
                assert!((r.area() - *s as f32 * per_unit).abs() < 1.0);
                assert!(area.expand(0.01).contains_rect(*r));
            }
        }
        // No overlaps.
        for (a, ra) in rects.iter().enumerate() {
            for rb in &rects[a + 1..] {
                if ra.is_positive() && rb.is_positive() {
                    let i = ra.intersect(*rb);
                    assert!(i.width() < 0.5 || i.height() < 0.5);
                }
            }
        }
    }

    #[test]
    fn empty_input_is_fine() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        assert!(layout(&[], 0, area).is_empty());
        assert_eq!(layout(&[0, 0], 0, area).len(), 2);
    }
}
