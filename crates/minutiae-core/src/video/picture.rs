//! Turns what a screen shows into pictures that a movie encoder accepts.

use std::{collections::VecDeque, ops::Range, sync::Arc, time::Duration};

/// A picture in the NV12 format: brightness, then colour at half the size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picture(pub(super) Vec<u8>);

/// Width and height in pixels.
pub(super) type Size = (usize, usize);

impl Picture {
    /// A black picture. Both sides must be even.
    pub(super) fn black((width, height): Size) -> Self {
        let mut data = vec![16; width * height];
        data.resize(width * height * 3 / 2, 128);
        Self(data)
    }

    /// Scales BGRA pixels to fit into `size` and centres them on black, so
    /// that a resized window keeps its shape.
    pub(super) fn from_bgra(pixels: &[u8], source: Size, size: Size) -> Self {
        let mut picture = Self::black(size);
        if source.0 == 0 || source.1 == 0 || pixels.len() < source.0 * source.1 * 4 {
            return picture;
        }
        let scale = (size.0 as f64 / source.0 as f64).min(size.1 as f64 / source.1 as f64);
        let even = |length: usize, limit: usize| {
            (((length as f64 * scale / 2.0).round() as usize).max(1) * 2).min(limit)
        };
        let inner = (even(source.0, size.0), even(source.1, size.1));
        let left = (size.0 - inner.0) / 4 * 2;
        let top = (size.1 - inner.1) / 4 * 2;

        let (brightness, colour) = picture.0.split_at_mut(size.0 * size.1);
        let columns: Vec<_> = (0..inner.0)
            .map(|x| covered(x, inner.0, source.0))
            .collect();
        let mut rows = [vec![[0; 3]; inner.0], vec![[0; 3]; inner.0]];
        for y in (0..inner.1).step_by(2) {
            for (n, row) in rows.iter_mut().enumerate() {
                let lines = covered(y + n, inner.1, source.1);
                for (pixel, columns) in row.iter_mut().zip(&columns) {
                    *pixel = average(pixels, source.0, lines.clone(), columns.clone());
                }
                let start = (top + y + n) * size.0 + left;
                for (value, pixel) in brightness[start..].iter_mut().zip(row.iter()) {
                    *value = luma(*pixel);
                }
            }
            let start = (top + y) / 2 * size.0 + left;
            for (x, pair) in colour[start..start + inner.0]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .enumerate()
            {
                let mut sum = [0; 3];
                for pixel in rows.iter().flat_map(|row| &row[x * 2..x * 2 + 2]) {
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += value;
                    }
                }
                *pair = chroma(sum.map(|value| value / 4));
            }
        }
        picture
    }
}

/// The source pixels under pixel `n` of `count`.
fn covered(n: usize, count: usize, source: usize) -> Range<usize> {
    let start = n * source / count;
    start..((n + 1) * source / count).max(start + 1)
}

/// The mean blue, green and red of a part of the source.
fn average(pixels: &[u8], width: usize, rows: Range<usize>, columns: Range<usize>) -> [i32; 3] {
    let mut sum = [0_i32; 3];
    let count = (rows.len() * columns.len()) as i32;
    for row in rows {
        let line = &pixels[(row * width + columns.start) * 4..(row * width + columns.end) * 4];
        for pixel in line.as_chunks::<4>().0 {
            for (sum, value) in sum.iter_mut().zip(pixel) {
                *sum += i32::from(*value);
            }
        }
    }
    sum.map(|value| value / count)
}

// BT.709 with limited range, the usual choice for HD video.
fn luma([blue, green, red]: [i32; 3]) -> u8 {
    byte(16 + ((47 * red + 157 * green + 16 * blue + 128) >> 8))
}

fn chroma([blue, green, red]: [i32; 3]) -> [u8; 2] {
    [
        byte(128 + ((-26 * red - 86 * green + 112 * blue + 128) >> 8)),
        byte(128 + ((112 * red - 102 * green - 10 * blue + 128) >> 8)),
    ]
}

fn byte(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

/// Pictures that wait for the encoder, with the time each one appeared.
#[derive(Debug, Default)]
pub(super) struct Pictures(VecDeque<(Duration, Arc<Picture>)>);

impl Pictures {
    /// About 90 MB at full size, and only if the encoder is too slow.
    const LIMIT: usize = 30;

    pub(super) fn push(&mut self, time: Duration, picture: Picture) {
        self.0.push_back((time, Arc::new(picture)));
        if self.0.len() > Self::LIMIT {
            self.0.pop_front();
        }
    }

    /// What the screen showed at that time. A screen that does not change
    /// sends nothing, so the last picture stays valid.
    pub(super) fn at(&mut self, time: Duration) -> Option<Arc<Picture>> {
        while self.0.get(1).is_some_and(|(next, _)| *next <= time) {
            self.0.pop_front();
        }
        self.0.front().map(|(_, picture)| Arc::clone(picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(colour: [u8; 4], (width, height): Size) -> Vec<u8> {
        colour.repeat(width * height)
    }

    #[test]
    fn colours_are_converted() {
        for (bgra, expected) in [
            ([255, 255, 255, 255], [235, 128, 128]),
            ([0, 0, 0, 255], [16, 128, 128]),
            ([0, 0, 255, 255], [63, 102, 240]),
            ([255, 0, 0, 255], [32, 240, 118]),
        ] {
            let Picture(data) = Picture::from_bgra(&filled(bgra, (4, 4)), (4, 4), (4, 4));
            assert_eq!(data.len(), 24);
            for (value, expected) in [(data[5], 0), (data[16], 1), (data[17], 2)]
                .map(|(value, n)| (i32::from(value), expected[n]))
            {
                assert!((value - expected).abs() <= 1, "{bgra:?}: {value}");
            }
        }
    }

    #[test]
    fn a_picture_is_the_right_way_up_and_shrinks_evenly() {
        // White above black.
        let mut pixels = filled([255; 4], (8, 4));
        pixels.extend(filled([0; 4], (8, 4)));
        let Picture(data) = Picture::from_bgra(&pixels, (8, 8), (4, 4));
        assert_eq!(data[..8], [235; 8]);
        assert_eq!(data[8..16], [16; 8]);

        let striped = [[255; 4], [0; 4]].concat().repeat(32);
        let Picture(data) = Picture::from_bgra(&striped, (8, 8), (4, 4));
        assert!(data[..16].iter().all(|value| (124..=127).contains(value)));
    }

    #[test]
    fn another_shape_is_centred_on_black() {
        let Picture(data) = Picture::from_bgra(&filled([255; 4], (4, 8)), (4, 8), (8, 8));
        assert_eq!(data[..8], [16, 16, 235, 235, 235, 235, 16, 16]);
        let Picture(data) = Picture::from_bgra(&filled([255; 4], (9, 3)), (9, 3), (8, 8));
        assert_eq!(data[0], 16);
        assert_eq!(data[3 * 8], 235);
        assert_eq!(data.len(), 96);
    }

    #[test]
    fn incomplete_pixels_are_black() {
        let black = Picture::black((4, 4));
        assert_eq!(Picture::from_bgra(&[1, 2, 3], (4, 4), (4, 4)), black);
        assert_eq!(Picture::from_bgra(&[], (0, 0), (4, 4)), black);
    }

    #[test]
    fn a_still_screen_repeats_its_picture() {
        let picture = |value| Picture(vec![value]);
        let at = |pictures: &mut Pictures, ms| {
            pictures
                .at(Duration::from_millis(ms))
                .map(|picture| picture.0[0])
        };
        let mut pictures = Pictures::default();
        assert_eq!(at(&mut pictures, 0), None);
        pictures.push(Duration::from_millis(100), picture(1));
        pictures.push(Duration::from_millis(200), picture(2));
        assert_eq!(at(&mut pictures, 0), Some(1));
        assert_eq!(at(&mut pictures, 199), Some(1));
        assert_eq!(at(&mut pictures, 200), Some(2));
        assert_eq!(at(&mut pictures, 9_000), Some(2));
        for n in 0..100 {
            pictures.push(Duration::from_secs(10 + n), picture(3));
        }
        assert_eq!(pictures.0.len(), Pictures::LIMIT);
    }
}
