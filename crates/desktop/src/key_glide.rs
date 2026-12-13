//! What a key scrolls or pans glides there, instead of jumping: the
//! open file, and the canvas.
//!
//! Each press adds to what is left to scroll, and each frame takes a
//! share of that: fast at first, slowing at the end. Held down, the
//! presses keep adding, so the file moves on in one smooth run.

use std::time::Duration;

/// How quickly a glide settles: about two thirds of what is left goes
/// in this long.
const SETTLE: Duration = Duration::from_millis(50);
/// Less than this left, in pixels: the glide is over.
const DONE: f32 = 0.5;

/// What is left to scroll, in pixels: down is positive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyGlide {
    left: f32,
}

impl KeyGlide {
    /// Adds `dy` to what is left.
    pub fn add(&mut self, dy: f32) {
        self.left += dy;
    }

    /// Keeps what is left between `up`, zero or less, and `down`: the
    /// room there is above and below.
    pub fn keep_within(&mut self, up: f32, down: f32) {
        self.left = self.left.clamp(up, down);
    }

    /// The move to make for a frame `elapsed` after the last one, and
    /// whether the glide is over.
    pub fn step(&mut self, elapsed: Duration) -> (f32, bool) {
        let share = 1.0 - (-elapsed.as_secs_f32() / SETTLE.as_secs_f32()).exp();
        let mut by = self.left * share;
        if (self.left - by).abs() < DONE {
            by = self.left;
        }
        self.left -= by;
        (by, self.left == 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn a_press_glides_its_whole_way_and_stops() {
        let mut g = KeyGlide::default();
        g.add(60.0);
        let mut moved = 0.0;
        let mut frames = 0;
        loop {
            let (by, done) = g.step(FRAME);
            moved += by;
            frames += 1;
            if done {
                break;
            }
        }
        assert!((moved - 60.0).abs() < 1e-3, "{moved}");
        assert!((5..30).contains(&frames), "{frames} frames");
    }

    #[test]
    fn it_starts_fast_and_slows_down() {
        let mut g = KeyGlide::default();
        g.add(-100.0);
        let (first, _) = g.step(FRAME);
        let (second, _) = g.step(FRAME);
        assert!(first < second && second < 0.0);
    }

    #[test]
    fn presses_add_up() {
        let mut g = KeyGlide::default();
        g.add(60.0);
        let (first, _) = g.step(FRAME);
        g.add(60.0);
        let mut moved = first;
        loop {
            let (by, done) = g.step(FRAME);
            moved += by;
            if done {
                break;
            }
        }
        assert!((moved - 120.0).abs() < 1e-3, "{moved}");
    }

    #[test]
    fn it_stops_short_of_the_ends() {
        let mut g = KeyGlide::default();
        g.add(f32::MAX);
        g.keep_within(-10.0, 300.0);
        assert_eq!(g, KeyGlide { left: 300.0 });
        g.add(f32::MIN);
        g.keep_within(-10.0, 300.0);
        assert_eq!(g, KeyGlide { left: -10.0 });
    }
}
