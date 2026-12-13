//! Tells a mouse wheel from a trackpad, so the wheel zooms the canvas and
//! a trackpad pans it.
//!
//! A plain wheel sends whole lines, which is easy. But on a Mac a mouse
//! with smooth scrolling (Logi Options+, Mac Mouse Fix, and the like)
//! sends pixels, as a trackpad does. What still tells them apart: a
//! trackpad gesture starts with a "began" phase, and a wheel never sends
//! one. The momentum after a trackpad flick comes without a phase too,
//! but it follows the gesture with no pause, so it stays a trackpad.
//!
//! Only on a Mac: elsewhere a trackpad may not send "began".

use std::time::{Duration, Instant};

use gpui_kit::TouchPhase;

/// Longer than this between two events starts a new scroll.
const PAUSE: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Wheel {
    last: Option<Instant>,
    trackpad: bool,
}

impl Wheel {
    /// Whether the scroll of pixels that came at `now` is from a
    /// trackpad. Call it for every such event, in order.
    pub fn trackpad(&mut self, phase: TouchPhase, now: Instant) -> bool {
        let paused = self.last.is_none_or(|t| now.duration_since(t) > PAUSE);
        self.last = Some(now);
        if phase == TouchPhase::Started {
            self.trackpad = true;
        } else if paused {
            // A scroll that starts without "began" is a wheel.
            self.trackpad = false;
        }
        self.trackpad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64, start: Instant) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_smooth_wheel_is_not_a_trackpad() {
        let t = Instant::now();
        let mut w = Wheel::default();
        assert!(!w.trackpad(TouchPhase::Moved, at(0, t)));
        assert!(!w.trackpad(TouchPhase::Moved, at(16, t)));
        assert!(!w.trackpad(TouchPhase::Moved, at(32, t)));
    }

    #[test]
    fn a_gesture_and_its_momentum_are_a_trackpad() {
        let t = Instant::now();
        let mut w = Wheel::default();
        assert!(w.trackpad(TouchPhase::Started, at(0, t)));
        assert!(w.trackpad(TouchPhase::Moved, at(16, t)));
        assert!(w.trackpad(TouchPhase::Ended, at(32, t)));
        // Momentum: no phase, but no pause either.
        assert!(w.trackpad(TouchPhase::Moved, at(48, t)));
        assert!(w.trackpad(TouchPhase::Moved, at(64, t)));
    }

    #[test]
    fn a_wheel_after_a_pause_is_a_wheel_again() {
        let t = Instant::now();
        let mut w = Wheel::default();
        w.trackpad(TouchPhase::Started, at(0, t));
        w.trackpad(TouchPhase::Ended, at(16, t));
        assert!(!w.trackpad(TouchPhase::Moved, at(600, t)));
        // And a trackpad after the wheel.
        assert!(w.trackpad(TouchPhase::Started, at(620, t)));
    }
}
