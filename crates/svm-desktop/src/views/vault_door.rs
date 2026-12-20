//! The vault door of the lock screen: two leaves and a round lock over the seam.
//!
//! The lock is mounted on the left leaf and moves with it. Everything here is a function of time and colours; the lock
//! screen owns the state.

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{div, px, radians, relative, svg, Div, Hsla, Pixels, Rgba, Transformation};

use crate::{assets, theme::Palette};

/// One turn of the lock while the password is being checked.
const TURN: Duration = Duration::from_millis(1200);
/// The lock settling back after a failed attempt.
const RETURN: Duration = Duration::from_millis(350);
/// The last spin once the vault is open, with the rim turning green.
const SPIN: Duration = Duration::from_millis(500);
/// The leaves sliding apart, after the spin.
const SLIDE: Duration = Duration::from_millis(650);
/// The password panel fading out.
const FADE: Duration = Duration::from_millis(200);
/// The whole opening, from the unlock to the leaves being out of sight.
pub const OPENING: Duration = Duration::from_millis(1150);

/// The leaves meeting again when the vault is locked.
const CLOSE: Duration = Duration::from_millis(450);
/// The lock turning shut after that, with the rim losing its green.
const LATCH: Duration = Duration::from_millis(350);

/// What the lock is doing. Angles are in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    /// The password is being checked.
    Turning {
        since: Instant,
    },
    /// It was wrong: back to the resting position.
    Returning {
        since: Instant,
        from: f32,
    },
    /// The vault was just locked: close, then turn shut.
    Closing {
        since: Instant,
    },
    /// It was right: spin, then open.
    Opening {
        since: Instant,
        from: f32,
    },
}

/// How the door looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub angle: f32,
    /// 0 for the resting rim colour, 1 for green.
    pub unlocked: f32,
    /// 0 closed, 1 fully open.
    pub open: f32,
    pub panel_opacity: f32,
    /// Whether another frame will follow.
    pub moving: bool,
}

fn progress(elapsed: Duration, duration: Duration) -> f32 {
    (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.)
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4. * t.powi(3)
    } else {
        1. - (2. - 2. * t).powi(3) / 2.
    }
}

impl Motion {
    pub fn frame(self, now: Instant) -> Frame {
        let still = Frame {
            angle: 0.,
            unlocked: 0.,
            open: 0.,
            panel_opacity: 1.,
            moving: false,
        };
        match self {
            Self::Still => still,
            Self::Turning { since } => Frame {
                angle: now.duration_since(since).as_secs_f32() / TURN.as_secs_f32() * 360. % 360.,
                moving: true,
                ..still
            },
            Self::Returning { since, from } => {
                let t = progress(now.duration_since(since), RETURN);
                // The short way round.
                let rest = if from > 180. { 360. } else { 0. };
                Frame {
                    angle: from + (rest - from) * ease_out(t),
                    moving: t < 1.,
                    ..still
                }
            }
            Self::Closing { since } => {
                let elapsed = now.duration_since(since);
                let latch = progress(elapsed.saturating_sub(CLOSE), LATCH);
                Frame {
                    // The other way round than when it opens.
                    angle: 360. * (1. - ease_out(latch)),
                    unlocked: 1. - latch,
                    open: 1. - ease_in_out(progress(elapsed, CLOSE)),
                    panel_opacity: progress(elapsed.saturating_sub(CLOSE), FADE),
                    moving: elapsed < CLOSE + LATCH,
                }
            }
            Self::Opening { since, from } => {
                let elapsed = now.duration_since(since);
                // At least half a turn more, ending upright.
                let rest = ((from + 180.) / 360.).ceil() * 360.;
                Frame {
                    angle: from + (rest - from) * ease_out(progress(elapsed, SPIN)),
                    unlocked: progress(elapsed, SPIN),
                    open: ease_in_out(progress(elapsed.saturating_sub(SPIN), SLIDE)),
                    panel_opacity: 1. - progress(elapsed, FADE),
                    moving: elapsed < OPENING,
                }
            }
        }
    }
}

fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(from), Rgba::from(to));
    let at = |a: f32, b: f32| a + (b - a) * t;
    Rgba {
        r: at(a.r, b.r),
        g: at(a.g, b.g),
        b: at(a.b, b.b),
        a: at(a.a, b.a),
    }
    .into()
}

/// Both leaves, filling their (relative, clipped) parent. `center` is the
/// height of the lock's middle as a fraction of the door, `radius` its size.
pub fn doors(frame: Frame, failed: bool, center: f32, radius: Pixels, p: &Palette) -> [Div; 2] {
    let away = relative(-0.5 * frame.open);
    let right = leaf(p).right(away).child(seam(p).left_0());
    // Last, so the lock lies over the right leaf. It sticks out of its own leaf,
    // which therefore slides that much further to take it out of sight.
    let left = leaf(p)
        .left(away)
        .ml(-radius * frame.open)
        .child(seam(p).right_0())
        .child(
            div()
                .absolute()
                .right(-radius)
                .top(relative(center))
                .mt(-radius)
                .child(lock(frame, failed, radius, p)),
        );
    [right, left]
}

fn seam(p: &Palette) -> Div {
    div()
        .absolute()
        .top_0()
        .h_full()
        .w(px(1.))
        .bg(p.border_strong)
}

/// One leaf: a raised panel with a bolt in each corner.
fn leaf(p: &Palette) -> Div {
    let bolt = || {
        div()
            .absolute()
            .size(px(8.))
            .rounded_full()
            .bg(p.border_strong)
    };
    let inset = px(14.);
    div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.5))
        .bg(p.chrome)
        .child(
            div()
                .absolute()
                .inset(px(20.))
                .rounded(px(14.))
                .border_1()
                .border_color(p.border_strong)
                .bg(p.surface)
                .child(bolt().top(inset).left(inset))
                .child(bolt().top(inset).right(inset))
                .child(bolt().bottom(inset).left(inset))
                .child(bolt().bottom(inset).right(inset)),
        )
}

fn lock(frame: Frame, failed: bool, radius: Pixels, p: &Palette) -> Div {
    let resting = if failed { p.danger } else { p.border_strong };
    let size = radius * 2.;
    div()
        .size(size)
        .rounded_full()
        .border(px(6.))
        .border_color(mix(resting, p.success, frame.unlocked))
        .bg(p.background)
        .shadow_md()
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(assets::icon_path("vault_dial"))
                .size(size - px(16.))
                .flex_none()
                .text_color(mix(p.muted_foreground, p.success, frame.unlocked))
                .with_transformation(Transformation::rotate(radians(frame.angle.to_radians()))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_door_opens_only_after_the_lock_has_turned_green() {
        let since = Instant::now();
        let at =
            |ms| Motion::Opening { since, from: 200. }.frame(since + Duration::from_millis(ms));
        assert_eq!((at(0).angle, at(0).unlocked, at(0).open), (200., 0., 0.));
        assert_eq!(
            (at(500).angle, at(500).unlocked, at(500).open),
            (720., 1., 0.)
        );
        assert!(at(800).open > 0. && at(800).open < 1. && at(800).moving);
        assert_eq!((at(1150).open, at(1150).moving), (1., false));
        assert_eq!(SPIN + SLIDE, OPENING);
    }

    #[test]
    fn locking_closes_the_door_before_the_lock_loses_its_green() {
        let since = Instant::now();
        let at = |ms| Motion::Closing { since }.frame(since + Duration::from_millis(ms));
        assert_eq!(
            (at(0).open, at(0).unlocked, at(0).panel_opacity),
            (1., 1., 0.)
        );
        assert!(at(225).open > 0. && at(225).open < 1.);
        assert_eq!((at(450).open, at(450).unlocked), (0., 1.));
        // Ends exactly where the lock rests.
        assert_eq!(at(800), Motion::Still.frame(since));
    }

    #[test]
    fn a_failed_attempt_brings_the_lock_back_without_green() {
        let since = Instant::now();
        let turning = Motion::Turning { since }.frame(since + Duration::from_millis(300));
        assert!((turning.angle - 90.).abs() < 0.1 && turning.moving);
        for (from, rest) in [(90., 0.), (270., 360.)] {
            let end = Motion::Returning { since, from }.frame(since + RETURN);
            assert_eq!((end.angle, end.unlocked, end.open), (rest, 0., 0.));
            assert!(!end.moving);
        }
    }
}
