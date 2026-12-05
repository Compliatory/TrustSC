//! The appearance of a keyboard-focused button (ADR-027, amendment on keyboard operation): two
//! bands inside the face, a light one at the edge and a dark one within it, so that one of them
//! stands out against any face or surround. Neither reaches the label, which keeps the contrast
//! of its approved pair.

use trustsc_ui::{OVERLAY_TEXT_COLOR, Rect, resolve_color_token};

/// The width of one band, in authored pixels, where the label leaves room for it.
const BAND: i64 = 3;
/// Below this a band is not clearly visible.
const MIN_BAND: i64 = 2;

/// The rectangles a focus ring is made of.
pub const FOCUS_RING_QUADS: usize = 8;

/// The ring of a button of face `face` whose label covers `label`, as rectangles and colours, all
/// inside the face and outside the label. On each side both bands are `min(3, margin / 2)` wide,
/// `margin` being the distance from the label to that edge; a side leaving less than 2 pixels a
/// band is not drawn, and its two rectangles are empty. `None` when neither top and bottom nor
/// left and right can both be drawn: no ring would be both visible and clear of the label.
pub fn focus_ring(
    face: Rect,
    label: Option<Rect>,
) -> Option<[(Rect, [f32; 4]); FOCUS_RING_QUADS]> {
    let (x, y) = (i64::from(face.x), i64::from(face.y));
    let (width, height) = (i64::from(face.width), i64::from(face.height));
    // Left, top, right, bottom.
    let margins = match label {
        Some(label) => {
            let left = i64::from(label.x) - x;
            let top = i64::from(label.y) - y;
            let right = width - left - i64::from(label.width);
            let bottom = height - top - i64::from(label.height);
            if left.min(top).min(right).min(bottom) < 0 {
                return None;
            }
            [left, top, right, bottom]
        }
        None => [width / 2, height / 2, width / 2, height / 2],
    };
    let [l, t, r, b] = margins.map(|margin| match BAND.min(margin / 2) {
        band if band < MIN_BAND => 0,
        band => band,
    });
    let across = t > 0 && b > 0 && height >= 2 * (t + b);
    let down = l > 0 && r > 0 && width >= 2 * (l + r);
    if !(across || down) || width < 2 * (l + r) || height < 2 * (t + b) {
        return None;
    }
    let outer = OVERLAY_TEXT_COLOR;
    let inner = resolve_color_token("Theme.Colors.TopbarBackground")?;
    // Within the face, whose coordinates are `i32`.
    let rect = |x: i64, y: i64, width: i64, height: i64| Rect {
        x: x as i32,
        y: y as i32,
        width: width as u32,
        height: height as u32,
    };
    // Top, bottom, then the sides between them.
    let band = |left: i64, top: i64, w: i64, h: i64| {
        [
            rect(left, top, w, t),
            rect(left, top + h - b, w, b),
            rect(left, top + t, l, h - t - b),
            rect(left + w - r, top + t, r, h - t - b),
        ]
    };
    let outside = band(x, y, width, height);
    let inside = band(x + l, y + t, width - l - r, height - t - b);
    Some(std::array::from_fn(|index| {
        if index < 4 {
            (outside[index], outer)
        } else {
            (inside[index - 4], inner)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn overlaps(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.width as i32
            && b.x < a.x + a.width as i32
            && a.y < b.y + b.height as i32
            && b.y < a.y + a.height as i32
    }

    #[test]
    fn stays_inside_the_face_and_clear_of_the_label() {
        let face = rect(10, 20, 100, 40);
        for (margin, band) in [(4_u32, 2_u32), (5, 2), (6, 3), (12, 3)] {
            let label = rect(
                10 + margin as i32,
                20 + margin as i32,
                100 - 2 * margin,
                40 - 2 * margin,
            );
            let ring = focus_ring(face, Some(label)).unwrap();
            assert_eq!(ring[0].0, rect(10, 20, 100, band));
            assert_eq!(ring[4].0.y, 20 + band as i32);
            for (part, _) in &ring {
                assert!(!overlaps(part, &label), "margin {margin}: {part:?}");
                assert!(part.x >= 10 && part.y >= 20);
                assert!(part.x + part.width as i32 <= 110);
                assert!(part.y + part.height as i32 <= 60);
            }
        }
        assert!(focus_ring(face, None).is_some());
    }

    #[test]
    fn a_side_without_room_is_left_out() {
        // A wide label: 2 pixels left and right, 20 above and below.
        let ring = focus_ring(rect(0, 0, 100, 60), Some(rect(2, 20, 96, 20))).unwrap();
        assert_eq!(ring[0].0, rect(0, 0, 100, 3));
        assert_eq!(ring[4].0, rect(0, 3, 100, 3));
        for index in [2, 3, 6, 7] {
            assert_eq!(ring[index].0.width, 0);
        }
    }

    #[test]
    fn is_refused_when_the_label_leaves_no_room() {
        assert!(focus_ring(rect(0, 0, 100, 40), Some(rect(3, 3, 94, 34))).is_none());
        // Room on one side of each pair only.
        assert!(focus_ring(rect(0, 0, 100, 40), Some(rect(10, 10, 90, 30))).is_none());
        assert!(focus_ring(rect(0, 0, 100, 40), Some(rect(-1, 10, 80, 10))).is_none());
        assert!(focus_ring(rect(0, 0, 3, 3), None).is_none());
    }
}
