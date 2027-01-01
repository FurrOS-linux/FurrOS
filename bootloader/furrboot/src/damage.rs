//! Track changes in small tiles. Otherwise two distant animations (portrait,
//! highlight, or even two snowflakes) turn into a nearly full-screen write.
//! One word per strip, allocated once, even for an explicit high-DPI mode.

const ROWS: usize = 16;

pub fn strips(height: usize) -> usize {
    height.div_ceil(ROWS)
}

fn tile_width(width: usize) -> usize {
    // At most 64 columns, with each tile an integral number of cache lines.
    width.div_ceil(64).next_multiple_of(16)
}

/// Find changes in RAM. Never read back from uncached video memory.
pub fn mark(width: usize, before: &[u32], after: &[u32], masks: &mut [u64]) {
    let step = tile_width(width);
    for ((a, b), mask) in before.chunks(width * ROWS).zip(after.chunks(width * ROWS)).zip(masks) {
        let mut dirty = 0u64;
        for (old, new) in a.chunks(width).zip(b.chunks(width)) {
            let mut bit = 1u64;
            for (p, q) in old.chunks(step).zip(new.chunks(step)) {
                if dirty & bit == 0 && p != q {
                    dirty |= bit;
                }
                bit <<= 1;
            }
        }
        *mask = dirty;
    }
}

/// Merge adjacent tiles into rectangles before calling the firmware. A run
/// can continue through a wider strip; leave the overhang for the next pass.
pub fn visit(
    width: usize,
    height: usize,
    masks: &mut [u64],
    mut send: impl FnMut(usize, usize, usize, usize) -> bool,
) -> bool {
    let step = tile_width(width);
    for top in 0..masks.len() {
        while masks[top] != 0 {
            let left = masks[top].trailing_zeros();
            let count = (masks[top] >> left).trailing_ones();
            let bits = (u64::MAX >> (64 - count)) << left;
            let mut bottom = top;
            while bottom < masks.len() && masks[bottom] & bits == bits {
                masks[bottom] &= !bits;
                bottom += 1;
            }
            let x = left as usize * step;
            let y = top * ROWS;
            let w = (count as usize * step).min(width - x);
            let h = (bottom * ROWS).min(height) - y;
            if !send(x, y, w, h) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn check(width: usize, height: usize, changed: impl Fn(usize, usize) -> bool) -> (usize, usize) {
        let old = vec![0; width * height];
        let mut frame = old.clone();
        for (i, p) in frame.iter_mut().enumerate() {
            if changed(i % width, i / width) {
                *p = 0xff1234;
            }
        }
        let mut masks = vec![u64::MAX; strips(height)];
        mark(width, &old, &frame, &mut masks);
        let mut out = old;
        let mut written = vec![false; out.len()];
        let (mut calls, mut pixels) = (0, 0);
        assert!(visit(width, height, &mut masks, |x, y, w, h| {
            assert!(w > 0 && h > 0 && x + w <= width && y + h <= height);
            calls += 1;
            pixels += w * h;
            for row in y..y + h {
                let span = row * width + x..row * width + x + w;
                assert!(!written[span.clone()].contains(&true));
                written[span.clone()].fill(true);
                out[span.clone()].copy_from_slice(&frame[span]);
            }
            true
        }));
        assert_eq!(frame, out);
        assert!(masks.iter().all(|&m| m == 0));
        (calls, pixels)
    }

    #[test]
    fn unchanged_and_full_width_including_the_64th_tile() {
        for (w, h) in [(1, 1), (1024, 33), (2048, 63), (1366, 31), (3840, 32)] {
            assert_eq!(check(w, h, |_, _| false), (0, 0));
            assert_eq!(check(w, h, |_, _| true), (1, w * h));
        }
    }

    #[test]
    fn distant_motion_does_not_send_the_gap() {
        let (calls, pixels) = check(1920, 1080, |x, y| (x == 0 || x == 1919) && y == 1079);
        assert_eq!(calls, 2);
        assert!(pixels <= 2 * 32 * 16);
    }

    #[test]
    fn changing_overlapping_runs_preserve_every_pixel() {
        for w in [17, 127, 800, 1024, 1025, 1366, 1920, 2048, 2560] {
            check(w, 83, |x, y| {
                (x + 23 * y) % 371 == 0 || (y > 30 && x < 97) || (y == 0 && x + 1 == w)
            });
        }
    }

    #[test]
    fn failed_transfer_is_reported_and_a_new_pass_can_retry() {
        let mut masks = [0];
        mark(64, &[0; 64], &[1; 64], &mut masks);
        assert!(!visit(64, 1, &mut masks, |_, _, _, _| false));
        mark(64, &[0; 64], &[1; 64], &mut masks);
        assert!(visit(64, 1, &mut masks, |x, y, w, h| (x, y, w, h) == (0, 0, 64, 1)));
    }
}
