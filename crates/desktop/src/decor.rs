//! What a theme draws besides its colors. Christmas: snow behind the
//! cards and on top of them, a string of lights under the top bar, and a
//! candy cane progress bar. Pride: the flag's stripes under the top bar,
//! lines in its colors, and a progress bar in them.
//!
//! Only the snow and the lights move, and only in the window in front.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::cards::Place;
use crate::theme::Palette;
use crate::themes::logic::Decor;

/// How often the snow moves.
const SNOW_TICK: Duration = Duration::from_millis(40);
/// How often other lights go dim.
const LIGHTS_TICK: Duration = Duration::from_millis(700);
const FLAKES: usize = 90;
const SNOW: u32 = 0xeaf2ff;
/// Red, gold, green and blue.
const LIGHTS: [u32; 4] = [0xff4d4d, 0xffc93c, 0x3ddc84, 0x4db5ff];
/// How wide one swag of the string is, and how far it hangs.
const SWAG: f32 = 150.0;
const SAG: f32 = 7.0;
/// Bulbs on one swag.
const BULBS: usize = 4;

/// Where a [`DecorView`] draws.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    /// The strip under the top bar.
    Trim,
    /// Behind the canvas's cards.
    Sky,
}

/// A part of the decoration. A view of its own, so a frame of it does
/// not draw the canvas again.
pub struct DecorView {
    part: Part,
    start: Instant,
    /// The next frame, on its way.
    tick: Option<Task<()>>,
    active: Option<Subscription>,
}

impl DecorView {
    pub fn new(part: Part) -> Self {
        DecorView {
            part,
            start: Instant::now(),
            tick: None,
            active: None,
        }
    }

    /// Asks for the next frame, `after` from now, unless the window is
    /// behind others.
    fn keep_moving(&mut self, after: Duration, window: &mut Window, cx: &mut Context<Self>) {
        if self.active.is_none() {
            self.active = Some(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        }
        if self.tick.is_some() || !window.is_window_active() {
            return;
        }
        self.tick = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                this.tick = None;
                cx.notify();
            });
        }));
    }
}

impl Render for DecorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let t = self.start.elapsed().as_secs_f32();
        match (pal.decor, self.part) {
            (Decor::Christmas, Part::Sky) => {
                self.keep_moving(SNOW_TICK, window, cx);
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| paint_snow(b, t, window),
                )
                .size_full()
                .into_any_element()
            }
            (Decor::Christmas, Part::Trim) => {
                self.keep_moving(LIGHTS_TICK, window, cx);
                let step = (t / LIGHTS_TICK.as_secs_f32()) as usize;
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| paint_lights(b, step, &pal, window),
                )
                .w_full()
                .h(px(20.0))
                .into_any_element()
            }
            (Decor::Pride, Part::Trim) => div()
                .w_full()
                .children(pal.repos.map(|c| div().w_full().h(px(2.0)).bg(c)))
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }
}

/// A number from 0 to 1 that looks random, the same each time for `i`.
fn random(i: usize, salt: u32) -> f32 {
    let mut x = (i as u32 + 1).wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    x = (x ^ (x >> 12)).wrapping_mul(0x297a_2d39);
    ((x ^ (x >> 15)) & 0xffff) as f32 / 65535.0
}

/// Where flake `i` is after `t` seconds in a sky of `w` by `h`: its
/// middle, and its radius. Big flakes fall faster, as if nearer.
fn flake(i: usize, t: f32, w: f32, h: f32) -> (f32, f32, f32) {
    let near = random(i, 1);
    let r = 1.0 + 2.2 * near;
    let fall = 14.0 + 30.0 * near;
    let sway = (t * (0.3 + 0.5 * random(i, 2)) + 6.3 * random(i, 3)).sin() * 14.0;
    let y = (random(i, 4) * (h + 2.0 * r) + t * fall).rem_euclid(h + 2.0 * r) - r;
    (random(i, 5) * w + sway, y, r)
}

fn dot(x: f32, y: f32, r: f32, color: Hsla) -> PaintQuad {
    fill(
        Bounds::new(point(px(x - r), px(y - r)), size(px(r * 2.0), px(r * 2.0))),
        color,
    )
    .corner_radii(px(r))
}

fn paint_snow(b: Bounds<Pixels>, t: f32, window: &mut Window) {
    let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
    let snow = Hsla::from(rgb(SNOW));
    window.paint_layer(b, |window| {
        for i in 0..FLAKES {
            let (x, y, r) = flake(i, t, w, h);
            let mut q = dot(x, y, r, snow.opacity(0.25 + 0.5 * random(i, 1)));
            q.bounds.origin += b.origin;
            window.paint_quad(q);
        }
    });
}

fn paint_lights(b: Bounds<Pixels>, step: usize, pal: &Palette, window: &mut Window) {
    let (left, top) = (b.left().as_f32(), b.top().as_f32());
    let swags = (b.size.width.as_f32() / SWAG).ceil() as usize;
    window.paint_layer(b, |window| {
        for s in 0..swags {
            let x = left + s as f32 * SWAG;
            let at = |dx: f32, dy: f32| point(px(x + dx), px(top + dy));
            // Control points 4/3 as low as the wire's middle hangs.
            let low = SAG * 4.0 / 3.0;
            let mut wire = PathBuilder::stroke(px(1.5));
            wire.move_to(at(0.0, 1.0));
            wire.cubic_bezier_to(
                at(SWAG, 1.0),
                at(SWAG / 3.0, 1.0 + low),
                at(SWAG * 2.0 / 3.0, 1.0 + low),
            );
            if let Ok(wire) = wire.build() {
                window.paint_path(wire, pal.muted.opacity(0.7));
            }
            for n in 0..BULBS {
                let i = s * BULBS + n;
                let u = (n as f32 + 0.5) / BULBS as f32;
                let (bx, by) = (x + u * SWAG, top + 1.0 + SAG * 4.0 * u * (1.0 - u));
                let color = Hsla::from(rgb(LIGHTS[i % LIGHTS.len()]));
                let lit = !(i * 3 + step).is_multiple_of(5);
                if lit {
                    window.paint_quad(dot(bx, by + 5.0, 8.0, color.opacity(0.22)));
                }
                window.paint_quad(
                    fill(
                        Bounds::new(point(px(bx - 3.0), px(by)), size(px(6.0), px(9.0))),
                        color.opacity(if lit { 1.0 } else { 0.4 }),
                    )
                    .corner_radii(px(3.0)),
                );
            }
        }
    });
}

/// Snow on the top edge of the card at `p`: round lumps of many sizes,
/// low enough at the bottom to stay off its text.
pub fn snow_cap(out: &mut Vec<PaintQuad>, p: Place, dim: bool) {
    let color = Hsla::from(rgb(SNOW)).opacity(if dim { 0.2 } else { 1.0 });
    let z = p.z;
    // In from the card's round corners.
    let (from, wide) = (p.x + 5.0 * z, p.w - 10.0 * z);
    out.push(
        fill(
            Bounds::new(
                point(px(from), px(p.y - 2.5 * z)),
                size(px(wide), px(4.0 * z)),
            ),
            color,
        )
        .corner_radii(px(2.0 * z)),
    );
    // Too small to tell from a line, or faded, where lumps that lie over
    // each other would show.
    if z < 0.2 || dim {
        return;
    }
    let lumps = ((wide / z / 8.0) as usize).clamp(2, 60);
    for i in 0..lumps {
        let r = (2.5 + 3.5 * random(i, 6)) * z;
        let x = from + r + (wide - 2.0 * r) * i as f32 / (lumps - 1) as f32;
        out.push(dot(x, p.y + 3.0 * z - r, r, color));
    }
}

/// A plain line's color: the theme's rainbow for Pride, else `None`.
pub fn line(i: usize, pal: &Palette) -> Option<Hsla> {
    (pal.decor == Decor::Pride).then(|| pal.repos[i % pal.repos.len()].opacity(0.8))
}

/// The filled part of a progress bar that is `full` wide when done.
pub fn filled(width: f32, full: f32, pal: &Palette) -> Div {
    let stripes: Vec<Hsla> = match pal.decor {
        Decor::None => Vec::new(),
        Decor::Christmas => (0..12)
            .map(|i| rgb(if i % 2 == 0 { 0xe5383b } else { 0xffffff }).into())
            .collect(),
        Decor::Pride => pal.repos.to_vec(),
    };
    let each = full / stripes.len().max(1) as f32;
    div()
        .h_full()
        .w(px(width))
        .flex()
        .overflow_hidden()
        .when(stripes.is_empty(), |el| el.bg(pal.added))
        .children(
            stripes
                .into_iter()
                .map(|c| div().flex_none().h_full().w(px(each)).bg(c)),
        )
}

#[cfg(test)]
mod tests {
    use super::{Decor, FLAKES, Palette, flake, line};

    #[test]
    fn flakes_stay_in_the_sky_and_fall() {
        for i in 0..FLAKES {
            for t in [0.0, 3.3, 500.0, 90_000.0] {
                let (x, y, r) = flake(i, t, 800.0, 600.0);
                assert!((-15.0..=815.0).contains(&x), "{x}");
                assert!((-r..=600.0 + r).contains(&y), "{y}");
            }
        }
        let falls = (0..FLAKES)
            .filter(|&i| flake(i, 0.1, 800.0, 600.0).1 > flake(i, 0.0, 800.0, 600.0).1)
            .count();
        // All but the few that start again at the top.
        assert!(falls > FLAKES * 9 / 10);
    }

    #[test]
    fn only_the_two_themes_are_decorated() {
        for t in crate::themes::logic::built_in() {
            let pal = Palette::of_theme(t, None);
            let decor = match t.id.as_str() {
                "christmas" => Decor::Christmas,
                "pride" => Decor::Pride,
                _ => Decor::None,
            };
            assert_eq!(pal.decor, decor, "{}", t.id);
            assert_eq!(line(7, &pal).is_some(), t.id == "pride");
        }
    }
}
