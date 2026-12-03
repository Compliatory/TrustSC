//! PPM input and pure pixel compositing: integer downscaling, node outlines and numbered callout
//! markers drawn with a built-in 3x5 digit font. Integer arithmetic only, so output bytes are
//! identical on every host.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// A node rectangle in the capture's pixel space.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

impl Region {
    fn contains(self, x: i64, y: i64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    fn encloses(self, other: Region) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.height <= self.y + self.height
    }
}

const ACCENT: [u8; 3] = [214, 0, 143];
const INK: [u8; 3] = [255, 255, 255];
const MARKER_RADIUS: i64 = 11;
const DIGIT_SCALE: i64 = 2;
const OUTLINE: i64 = 2;

/// Rows of each digit's 3x5 bitmap, most significant bit leftmost.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Parses the binary PPM the capture run writes (`P6\n<w> <h>\n255\n<rgb>`), and nothing else.
pub fn parse_ppm(bytes: &[u8]) -> Result<Image, String> {
    let mut lines = bytes.splitn(4, |byte| *byte == b'\n');
    let (Some(magic), Some(size), Some(maximum), Some(rgb)) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return Err("truncated PPM header".to_string());
    };
    if magic != b"P6" || maximum != b"255" {
        return Err("only binary P6 PPM with a maximum of 255 is supported".to_string());
    }
    let size = std::str::from_utf8(size).map_err(|_| "PPM size line is not text")?;
    let mut parts = size.split(' ');
    let mut dimension = || -> Result<u32, String> {
        parts
            .next()
            .and_then(|value| value.parse().ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| format!("invalid PPM size line '{size}'"))
    };
    let (width, height) = (dimension()?, dimension()?);
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or("PPM size overflows")?;
    if rgb.len() != expected {
        return Err(format!(
            "PPM declares {width}x{height} but carries {} pixel bytes",
            rgb.len()
        ));
    }
    Ok(Image {
        width,
        height,
        rgb: rgb.to_vec(),
    })
}

impl Image {
    /// Box-filters by an integer `divisor`; trailing rows/columns that do not fill a whole box
    /// are dropped.
    pub fn downscale(&self, divisor: u32) -> Result<Image, String> {
        if divisor == 0 || self.width / divisor == 0 || self.height / divisor == 0 {
            return Err(format!(
                "cannot downscale a {}x{} capture by {divisor}",
                self.width, self.height
            ));
        }
        let (width, height) = (self.width / divisor, self.height / divisor);
        let samples = u64::from(divisor) * u64::from(divisor);
        let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u64; 3];
                for dy in 0..divisor {
                    for dx in 0..divisor {
                        let offset = (((y * divisor + dy) as usize) * (self.width as usize)
                            + (x * divisor + dx) as usize)
                            * 3;
                        for (channel, total) in sum.iter_mut().enumerate() {
                            *total += u64::from(self.rgb[offset + channel]);
                        }
                    }
                }
                rgb.extend(sum.map(|total| ((total + samples / 2) / samples) as u8));
            }
        }
        Ok(Image { width, height, rgb })
    }

    fn put(&mut self, x: i64, y: i64, color: [u8; 3]) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let offset = ((y * i64::from(self.width) + x) * 3) as usize;
        self.rgb[offset..offset + 3].copy_from_slice(&color);
    }

    /// Outlines `region` just outside its bounds, so no pixel of the element itself is hidden. A
    /// side lying on the image border is left out, as is any pixel belonging to one of `others`:
    /// a neighbor must not be painted over either. An element enclosing `region` (its panel) is
    /// not a neighbor.
    pub fn outline(&mut self, region: Region, others: &[Region]) {
        let neighbors: Vec<Region> = others
            .iter()
            .copied()
            .filter(|other| !other.encloses(region))
            .collect();
        for y in region.y - OUTLINE..region.y + region.height + OUTLINE {
            for x in region.x - OUTLINE..region.x + region.width + OUTLINE {
                if !region.contains(x, y) && !neighbors.iter().any(|other| other.contains(x, y)) {
                    self.put(x, y, ACCENT);
                }
            }
        }
    }

    /// Draws a numbered disc immediately left of `region`'s top edge, so it does not hide the
    /// element's own leading text; at the image border it is pulled inside the image.
    pub fn marker(&mut self, region: Region, number: usize) {
        let clamp = |value: i64, limit: u32| {
            value.clamp(
                MARKER_RADIUS,
                (i64::from(limit) - 1 - MARKER_RADIUS).max(MARKER_RADIUS),
            )
        };
        let center_x = clamp(region.x - OUTLINE - MARKER_RADIUS, self.width);
        let center_y = clamp(region.y + MARKER_RADIUS, self.height);
        for dy in -MARKER_RADIUS..=MARKER_RADIUS {
            for dx in -MARKER_RADIUS..=MARKER_RADIUS {
                if dx * dx + dy * dy <= MARKER_RADIUS * MARKER_RADIUS {
                    self.put(center_x + dx, center_y + dy, ACCENT);
                }
            }
        }

        let digits: Vec<usize> = number
            .to_string()
            .bytes()
            .map(|byte| usize::from(byte - b'0'))
            .collect();
        let advance = 4 * DIGIT_SCALE;
        let text_width = digits.len() as i64 * advance - DIGIT_SCALE;
        let left = center_x - text_width / 2;
        let top = center_y - 5 * DIGIT_SCALE / 2;
        for (position, digit) in digits.iter().enumerate() {
            for (row, bits) in DIGITS[*digit].iter().enumerate() {
                for column in 0..3 {
                    if bits & (4 >> column) == 0 {
                        continue;
                    }
                    for sy in 0..DIGIT_SCALE {
                        for sx in 0..DIGIT_SCALE {
                            self.put(
                                left + position as i64 * advance + column * DIGIT_SCALE + sx,
                                top + row as i64 * DIGIT_SCALE + sy,
                                INK,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_ppm_whose_pixels_contain_newlines() {
        let image = parse_ppm(b"P6\n2 1\n255\n\n\n\nabc").expect("parses");
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgb, b"\n\n\nabc");
    }

    #[test]
    fn rejects_short_pixel_data_and_other_formats() {
        assert!(parse_ppm(b"P6\n2 2\n255\nabc").is_err());
        assert!(parse_ppm(b"P3\n1 1\n255\nabc").is_err());
        assert!(parse_ppm(b"P6\n0 1\n255\n").is_err());
    }

    #[test]
    fn downscale_averages_each_box() {
        let image = Image {
            width: 2,
            height: 2,
            rgb: vec![0, 0, 0, 10, 10, 10, 20, 20, 20, 30, 30, 30],
        };
        assert_eq!(image.downscale(2).expect("downscales").rgb, vec![15, 15, 15]);
        assert!(image.downscale(0).is_err());
        assert!(image.downscale(3).is_err());
    }

    #[test]
    fn outline_leaves_the_element_untouched() {
        let mut image = Image {
            width: 16,
            height: 16,
            rgb: vec![0; 16 * 16 * 3],
        };
        let panel = Region { x: 0, y: 0, width: 16, height: 16 };
        let neighbor = Region { x: 12, y: 4, width: 4, height: 8 };
        image.outline(Region { x: 4, y: 4, width: 8, height: 8 }, &[panel, neighbor]);
        let pixel = |x: usize, y: usize| image.rgb[(y * 16 + x) * 3..][..3].to_vec();
        for y in 4..12 {
            for x in 4..12 {
                assert_eq!(pixel(x, y), [0, 0, 0], "({x}, {y})");
            }
        }
        assert_eq!(pixel(3, 3), ACCENT);
        assert_eq!(pixel(12, 12), ACCENT);
        assert_eq!(pixel(12, 6), [0, 0, 0], "the touching neighbor is left alone");
    }

    #[test]
    fn marker_stays_inside_the_image_and_draws_ink() {
        let mut image = Image {
            width: 64,
            height: 64,
            rgb: vec![0; 64 * 64 * 3],
        };
        image.marker(
            Region { x: -50, y: 500, width: 10, height: 10 },
            12,
        );
        assert!(image.rgb.chunks_exact(3).any(|pixel| pixel == ACCENT));
        assert!(image.rgb.chunks_exact(3).any(|pixel| pixel == INK));
    }
}
