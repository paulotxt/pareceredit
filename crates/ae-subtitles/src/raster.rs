//! Coverage masks and the operations the styles need: outline (dilation),
//! soft shadow (box blur) and rounded rectangles.
//!
//! Everything is integer arithmetic or plain `f32` additions, multiplications,
//! divisions and square roots, which IEEE 754 rounds the same way on every
//! target: the native and WebAssembly builds must produce the same bytes.

use std::collections::VecDeque;

/// One byte of coverage per pixel, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mask {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height],
        }
    }

    #[cfg(test)]
    pub fn get(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0;
        }
        self.data[y as usize * self.width + x as usize]
    }

    /// Keeps the larger coverage where shapes overlap.
    pub fn stamp(&mut self, x: i64, y: i64, value: u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let cell = &mut self.data[y as usize * self.width + x as usize];
        *cell = (*cell).max(value);
    }

    /// Grows every shape by a disc of `radius` pixels: the outline.
    pub fn dilate(&self, radius: usize) -> Mask {
        if radius == 0 {
            return self.clone();
        }
        // Half width of the disc on each row offset, by integer square root.
        let half_widths: Vec<usize> = (0..=radius)
            .map(|dy| integer_sqrt(radius * radius - dy * dy))
            .collect();
        // Each distinct half width needs one horizontal running maximum.
        let mut rows_by_width: Vec<Option<Vec<u8>>> = vec![None; radius + 1];
        for &half in &half_widths {
            if rows_by_width[half].is_none() {
                rows_by_width[half] = Some(self.horizontal_max(half));
            }
        }
        let mut out = Mask::new(self.width, self.height);
        for y in 0..self.height {
            for (dy, &half) in half_widths.iter().enumerate() {
                let Some(row_max) = rows_by_width[half].as_ref() else {
                    continue;
                };
                for source_y in [y as i64 - dy as i64, y as i64 + dy as i64] {
                    if source_y < 0 || source_y as usize >= self.height {
                        continue;
                    }
                    let from = source_y as usize * self.width;
                    let to = y * self.width;
                    for x in 0..self.width {
                        let value = row_max[from + x];
                        let cell = &mut out.data[to + x];
                        if value > *cell {
                            *cell = value;
                        }
                    }
                }
            }
        }
        out
    }

    /// Maximum over `x - half ..= x + half` on each row, in linear time.
    fn horizontal_max(&self, half: usize) -> Vec<u8> {
        let mut out = vec![0; self.data.len()];
        let mut window: VecDeque<usize> = VecDeque::new();
        for y in 0..self.height {
            let row = &self.data[y * self.width..(y + 1) * self.width];
            window.clear();
            let mut next = 0;
            for x in 0..self.width {
                let right = (x + half).min(self.width - 1);
                while next <= right {
                    while window.back().is_some_and(|&i| row[i] <= row[next]) {
                        window.pop_back();
                    }
                    window.push_back(next);
                    next += 1;
                }
                while window.front().is_some_and(|&i| i + half < x) {
                    window.pop_front();
                }
                out[y * self.width + x] = window.front().map_or(0, |&i| row[i]);
            }
        }
        out
    }

    /// Box blur of `radius`, horizontally then vertically: a soft shadow.
    pub fn blur(&self, radius: usize) -> Mask {
        if radius == 0 {
            return self.clone();
        }
        let horizontal = blur_pass(&self.data, self.height, self.width, radius, self.width, 1);
        let data = blur_pass(&horizontal, self.width, self.height, radius, 1, self.width);
        Mask {
            width: self.width,
            height: self.height,
            data,
        }
    }

    /// Fills a rectangle whose corners are rounded with `radius`, with
    /// anti-aliased edges (16 samples per edge pixel).
    pub fn fill_rounded_rect(&mut self, left: f32, top: f32, right: f32, bottom: f32, radius: f32) {
        let radius = radius
            .min((right - left) / 2.0)
            .min((bottom - top) / 2.0)
            .max(0.0);
        let x0 = left.floor().max(0.0) as usize;
        let y0 = top.floor().max(0.0) as usize;
        let x1 = (right.ceil().max(0.0) as usize).min(self.width);
        let y1 = (bottom.ceil().max(0.0) as usize).min(self.height);
        let inside = |px: f32, py: f32| -> bool {
            if px < left || px >= right || py < top || py >= bottom {
                return false;
            }
            // Distance into the corner squares only.
            let cx = if px < left + radius {
                left + radius
            } else if px > right - radius {
                right - radius
            } else {
                return true;
            };
            let cy = if py < top + radius {
                top + radius
            } else if py > bottom - radius {
                bottom - radius
            } else {
                return true;
            };
            let (dx, dy) = (px - cx, py - cy);
            dx * dx + dy * dy <= radius * radius
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                        if inside(px, py) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.stamp(x as i64, y as i64, (hits * 255 / 16) as u8);
                }
            }
        }
    }
}

/// One direction of a box blur. `stride` steps along the blurred direction
/// and `line_stride` from one line to the next.
fn blur_pass(
    data: &[u8],
    lines: usize,
    length: usize,
    radius: usize,
    line_stride: usize,
    stride: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; data.len()];
    if length == 0 {
        return out;
    }
    let window = (2 * radius + 1) as u32;
    for line in 0..lines {
        let at = |i: usize| line * line_stride + i * stride;
        let mut sum: u32 = 0;
        for i in 0..=radius.min(length - 1) {
            sum += u32::from(data[at(i)]);
        }
        for i in 0..length {
            out[at(i)] = ((sum + window / 2) / window) as u8;
            if i + radius + 1 < length {
                sum += u32::from(data[at(i + radius + 1)]);
            }
            if i >= radius {
                sum -= u32::from(data[at(i - radius)]);
            }
        }
    }
    out
}

fn integer_sqrt(value: usize) -> usize {
    let mut root = 0;
    while (root + 1) * (root + 1) <= value {
        root += 1;
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(size: usize) -> Mask {
        let mut mask = Mask::new(size, size);
        mask.stamp(size as i64 / 2, size as i64 / 2, 255);
        mask
    }

    #[test]
    fn dilation_makes_a_disc() {
        let grown = dot(21).dilate(5);
        let at = |dx: i64, dy: i64| grown.get(10 + dx, 10 + dy);
        assert_eq!(at(5, 0), 255);
        assert_eq!(at(0, -5), 255);
        assert_eq!(at(3, 4), 255);
        assert_eq!(at(4, 4), 0);
        assert_eq!(at(6, 0), 0);
        assert_eq!(grown.data.iter().filter(|&&v| v == 255).count(), 81);
    }

    #[test]
    fn blur_spreads_and_keeps_the_total_close() {
        let mut mask = Mask::new(30, 30);
        mask.fill_rounded_rect(10.0, 10.0, 20.0, 20.0, 0.0);
        let soft = mask.blur(2);
        let total = |m: &Mask| m.data.iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(soft.get(8, 15) > 0);
        assert!(soft.get(15, 15) == 255);
        let (before, after) = (total(&mask), total(&soft));
        assert!(after.abs_diff(before) * 50 < before, "{before} vs {after}");
    }

    #[test]
    fn pill_corners_are_round_and_soft() {
        let mut mask = Mask::new(40, 20);
        mask.fill_rounded_rect(0.0, 0.0, 40.0, 20.0, 10.0);
        assert_eq!(mask.get(20, 10), 255);
        assert_eq!(mask.get(0, 0), 0);
        let edge = mask.get(2, 3);
        assert!(edge > 0 && edge < 255, "corner pixel {edge}");
    }
}
