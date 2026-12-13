//! Draws the app with no window, and saves it as a PNG, to see what it
//! looks like without a screen. Steps click, type and scroll first, as a
//! person would, so a shot can show any state of the app.
//!
//!     cargo run --features shot --bin shot -- OUT.png REPO [WIDTH HEIGHT] [STEP]...
//!
//! REPO `-` opens no repo, for the first page. Several repos joined with
//! commas, like `a,b`, open together on one canvas.
//!
//! The steps, run in order:
//!
//! - `card:NAME` clicks the card of the file whose path ends in NAME, or
//!   the group of files whose label has NAME in it.
//! - `open:NAME` clicks the functions button on that card, zoomed in
//!   far enough to show it.
//! - `fn:NAME` clicks the function card called NAME in an opened file.
//! - `tap:NAME` clicks the spot a view named, like `tap:refresh` or
//!   `tap:close-panel`. Views name them with `widgets::spot`.
//! - `shift-tap:NAME` clicks it with Shift held, like a shift-click in
//!   the branch graph.
//! - `ctrl-tap:NAME` clicks it with Ctrl held, like a Ctrl+click on a
//!   name to go to its definition.
//! - `right-tap:NAME` right-clicks it, to open its menu.
//! - `ctrl` holds Ctrl down until `ctrl-up`.
//! - `hover:NAME` points at a spot, and `hover:X,Y` at a point, without
//!   a click.
//! - `click:X,Y` clicks at a point in the window.
//! - `ctrl-click:X,Y` clicks there with Ctrl held, like a Ctrl+click on
//!   a name in a Diff card to follow it.
//! - `double:X,Y` double-clicks there, and `triple:X,Y` clicks three
//!   times, to select a word or a line.
//! - `middle:X,Y` clicks there with the mouse wheel.
//! - `right:X,Y` right-clicks there, to open the menu of what is there.
//! - `shift-click:X,Y` clicks there with Shift held, to grow a
//!   selection.
//! - `clip` prints what Ctrl+C put on the clipboard, between `---`
//!   lines.
//! - `bench-panel` scrolls the open file and prints the draw times.
//! - `drag:X,Y,X2,Y2` drags from one point to another.
//! - `move:X,Y` moves the mouse there, like onto a card for its note.
//! - `hold:X,Y,X2,Y2` drags without letting go, like a card mid-move;
//!   `up:X,Y` lets go there.
//! - `lock` turns Lock boxes on or off, as the menu's row does.
//! - `key:NAME` presses a key, like `key:w`, `key:escape`, `key:shift-j`
//!   or `key:ctrl-r`. `?` and `+` are keys of their own.
//! - `type:TEXT` types TEXT into the text field with the focus.
//! - `scroll:X,Y,DX,DY` scrolls at a point, as a trackpad does, in pixels.
//! - `wheel:X,Y,LINES` turns a mouse wheel at a point.
//! - `sh:COMMAND` runs a shell command in the repo, like an edit.
//! - `wait:MS` waits, and lets timers run that long, for live mode.
//! - `dark` shows the dark colors from now on, as in a dark window.
//! - `shot:FILE.png` saves what shows now, and goes on.
//! - `bench` times frames while the canvas pans and zooms.
//! - `stopped` shows "Canvas stopped", as when the server goes away.
//! - `notify:TITLE|BODY` puts a notification in the bell's list, as one
//!   from the server would.
//! - `bench-drag:X,Y` times frames while the card or box at that point is
//!   moved round in circles (with the lock off), and lets go after.
//! - `tab:REPO` opens REPO in a new tab, as the picker does. `a,b` opens
//!   both on one canvas.
//! - `back` and `forward` press the mouse's back and forward buttons,
//!   over the canvas.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use gpui_kit::*;
use kopling_desktop::app::Kopling;
use kopling_desktop::server::Server;

struct Shot {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    /// The app, in gpui-base's `Root` as in a real window.
    app: Entity<Kopling>,
    repo: String,
}

impl Shot {
    /// Draws a frame. What views asked for on the next frame runs first, as
    /// in a window: a cached view that glides draws again only so.
    fn draw(&mut self) -> Result<()> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx)
        })
    }

    /// Lets loading and gliding finish: draws for `ms` milliseconds.
    fn settle(&mut self, ms: u64) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            self.cx.run_until_parked();
            self.draw()?;
            if Instant::now() >= until {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn send(&mut self, event: PlatformInput) -> Result<()> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.dispatch_event(event, cx);
        })?;
        self.draw()
    }

    fn click(&mut self, at: Point<Pixels>) -> Result<()> {
        self.drag(at, at)
    }

    /// Ctrl, or ⌘ where the app reads it in Ctrl's place, as on a Mac.
    fn secondary(&mut self) -> Modifiers {
        self.cx.update(|cx| Modifiers::secondary_key(cx))
    }

    /// Holds Ctrl (⌘ on a Mac) down, or lets it go.
    fn ctrl(&mut self, down: bool) -> Result<()> {
        let modifiers = if down {
            self.secondary()
        } else {
            Modifiers::default()
        };
        self.send(PlatformInput::ModifiersChanged(ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        }))
    }

    /// A click with Shift held.
    fn shift_click(&mut self, position: Point<Pixels>) -> Result<()> {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        self.click_holding(position, modifiers)
    }

    /// A click with Ctrl (⌘ on a Mac) held, pressed before and let go
    /// after.
    fn ctrl_click(&mut self, position: Point<Pixels>) -> Result<()> {
        let modifiers = self.secondary();
        self.ctrl(true)?;
        self.click_holding(position, modifiers)?;
        self.ctrl(false)
    }

    /// A click with `modifiers` held.
    fn click_holding(&mut self, position: Point<Pixels>, modifiers: Modifiers) -> Result<()> {
        self.clicks(position, modifiers, 1)
    }

    /// `count` clicks in one, like 2 for a double-click.
    fn clicks(
        &mut self,
        position: Point<Pixels>,
        modifiers: Modifiers,
        count: usize,
    ) -> Result<()> {
        let button = MouseButton::Left;
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            modifiers,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: count,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: count,
            ..Default::default()
        }))
    }

    /// Presses `button` at `position`, down and then up, as a mouse does.
    fn press(&mut self, position: Point<Pixels>, button: MouseButton) -> Result<()> {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }))?;
        self.draw()
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<()> {
        self.hold(from, to)?;
        self.up(to)
    }

    /// Presses at `from` and moves to `to`, without letting go.
    fn hold(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<()> {
        let button = MouseButton::Left;
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: from,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            click_count: 1,
            ..Default::default()
        }))?;
        if from != to {
            // A few moves on the way, as a hand makes.
            for i in 1..=4 {
                let t = i as f32 / 4.0;
                self.send(PlatformInput::MouseMove(MouseMoveEvent {
                    position: from + (to - from) * t,
                    pressed_button: Some(button),
                    ..Default::default()
                }))?;
            }
        }
        Ok(())
    }

    fn up(&mut self, at: Point<Pixels>) -> Result<()> {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            click_count: 1,
            ..Default::default()
        }))
    }

    /// How long a frame takes to draw while a card or box is moved round.
    fn bench_drag(&mut self, at: Point<Pixels>) -> Result<()> {
        self.hold(at, at + point(px(10.0), px(0.0)))?;
        let mut times = Vec::new();
        for i in 0..120 {
            let a = i as f32 / 30.0 * std::f32::consts::TAU;
            let to = at + point(px(200.0 * a.cos()), px(120.0 * a.sin()));
            self.cx.update_window(self.window, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: to,
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            let started = Instant::now();
            self.draw()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "draw while moving a card: median {:.1} ms, slowest {:.1} ms",
            times[times.len() / 2],
            times[times.len() - 1]
        );
        let started = Instant::now();
        self.up(at + point(px(200.0), px(0.0)))?;
        self.cx.run_until_parked();
        self.draw()?;
        eprintln!(
            "drop, with new lines: {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(())
    }

    fn key(&mut self, keystroke: Keystroke) -> Result<()> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })?;
        self.draw()
    }

    fn save(&mut self, out: &str) -> Result<()> {
        self.draw()?;
        let image = self.cx.capture_screenshot(self.window)?;
        image.save(out).with_context(|| format!("saving {out}"))?;
        println!("{out}");
        Ok(())
    }

    /// Where the card or group called `name` shows in the window. The
    /// canvas pans to it first if it's out of view.
    fn spot(&mut self, name: &str) -> Result<Point<Pixels>> {
        let app = self.app.clone();
        let spot = self.cx.update_window(self.window, |root, _, cx| {
            let _ = root;
            let tab = app.read(cx).active()?;
            let canvas = tab.read(cx).canvas();
            canvas.update(cx, |canvas, cx| canvas.spot(name, cx))
        })?;
        spot.with_context(|| format!("no card called {name} shows"))
    }

    /// How long a frame takes to draw while panning and zooming. With no
    /// screen this is only a hint of the speed in a window.
    fn bench(&mut self) -> Result<()> {
        let tab = self
            .cx
            .update(|cx| self.app.read(cx).active().map(|tab| tab.read(cx).canvas()));
        let Some(tab) = tab else {
            bail!("no repo is open");
        };
        let mut times = Vec::new();
        for i in 0..60 {
            let factor = if i % 20 < 10 { 1.03 } else { 1.0 / 1.03 };
            self.cx
                .update(|cx| tab.update(cx, |c, cx| c.nudge(7.0, 3.0, factor, cx)));
            let started = Instant::now();
            self.draw()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "draw while panning: median {:.1} ms, slowest {:.1} ms",
            times[times.len() / 2],
            times[times.len() - 1]
        );
        Ok(())
    }

    /// Scrolls the open file down and up, with the mouse over its code,
    /// and prints the draw times: the panel's speed with no screen.
    fn bench_panel(&mut self) -> Result<()> {
        let panel = self
            .cx
            .update(|cx| self.app.read(cx).active().map(|tab| tab.read(cx).files()));
        let Some(panel) = panel else {
            bail!("no repo is open");
        };
        let mut times = Vec::new();
        for i in 0..60 {
            let dy = if i % 30 < 15 { -60.0 } else { 60.0 };
            self.cx
                .update(|cx| panel.update(cx, |p, cx| p.scroll_by(0.0, dy, cx)));
            let started = Instant::now();
            self.draw()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "draw while scrolling the panel: median {:.1} ms, slowest {:.1} ms",
            times[times.len() / 2],
            times[times.len() - 1]
        );
        Ok(())
    }

    fn step(&mut self, step: &str) -> Result<()> {
        let (name, rest) = step.split_once(':').unwrap_or((step, ""));
        let numbers = || -> Result<Vec<f32>> {
            rest.split(',')
                .map(|n| n.trim().parse().with_context(|| format!("in {step}")))
                .collect()
        };
        match name {
            "card" => {
                let at = self.spot(rest)?;
                self.click(at)?;
            }
            "open" | "fn" => {
                let at = self.spot(step)?;
                self.click(at)?;
            }
            "click" => match numbers()?.as_slice() {
                [x, y] => self.click(point(px(*x), px(*y)))?,
                _ => bail!("{step}: click:X,Y"),
            },
            "ctrl-click" => match numbers()?.as_slice() {
                [x, y] => self.ctrl_click(point(px(*x), px(*y)))?,
                _ => bail!("{step}: ctrl-click:X,Y"),
            },
            "double" | "triple" => match numbers()?.as_slice() {
                [x, y] => {
                    let count = if name == "double" { 2 } else { 3 };
                    self.clicks(point(px(*x), px(*y)), Modifiers::default(), count)?;
                    self.draw()?;
                }
                _ => bail!("{step}: {name}:X,Y"),
            },
            "right" => match numbers()?.as_slice() {
                [x, y] => self.press(point(px(*x), px(*y)), MouseButton::Right)?,
                _ => bail!("{step}: right:X,Y"),
            },
            "middle" => match numbers()?.as_slice() {
                [x, y] => self.press(point(px(*x), px(*y)), MouseButton::Middle)?,
                _ => bail!("{step}: middle:X,Y"),
            },
            "shift-click" => match numbers()?.as_slice() {
                [x, y] => self.shift_click(point(px(*x), px(*y)))?,
                _ => bail!("{step}: shift-click:X,Y"),
            },
            "clip" => {
                let text = self
                    .cx
                    .update(|cx| cx.read_from_clipboard())
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                println!("---\n{text}\n---");
            }
            "move" => match numbers()?.as_slice() {
                [x, y] => self.send(PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(*x), px(*y)),
                    ..Default::default()
                }))?,
                _ => bail!("{step}: move:X,Y"),
            },
            "drag" => match numbers()?.as_slice() {
                [x, y, x2, y2] => self.drag(point(px(*x), px(*y)), point(px(*x2), px(*y2)))?,
                _ => bail!("{step}: drag:X,Y,X2,Y2"),
            },
            "hold" => match numbers()?.as_slice() {
                [x, y, x2, y2] => self.hold(point(px(*x), px(*y)), point(px(*x2), px(*y2)))?,
                _ => bail!("{step}: hold:X,Y,X2,Y2"),
            },
            "up" => match numbers()?.as_slice() {
                [x, y] => self.up(point(px(*x), px(*y)))?,
                _ => bail!("{step}: up:X,Y"),
            },
            "lock" => self.cx.update_window(self.window, |_, window, cx| {
                window.dispatch_action(Box::new(kopling_desktop::moving::ToggleLock), cx)
            })?,
            "bench-drag" => match numbers()?.as_slice() {
                [x, y] => return self.bench_drag(point(px(*x), px(*y))),
                _ => bail!("{step}: bench-drag:X,Y"),
            },
            "tap" | "shift-tap" | "ctrl-tap" | "right-tap" => {
                let spot = kopling_desktop::widgets::spot_at(rest)
                    .with_context(|| format!("no spot called {rest} was drawn"))?;
                match name {
                    "tap" => self.click(spot.center())?,
                    "shift-tap" => self.shift_click(spot.center())?,
                    "right-tap" => self.press(spot.center(), MouseButton::Right)?,
                    _ => self.ctrl_click(spot.center())?,
                }
            }
            "hover" => {
                let at = match numbers().ok().as_deref() {
                    Some([x, y]) => point(px(*x), px(*y)),
                    _ => kopling_desktop::widgets::spot_at(rest)
                        .with_context(|| format!("no spot called {rest} was drawn"))?
                        .center(),
                };
                self.send(PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    ..Default::default()
                }))?;
            }
            "ctrl" => self.ctrl(true)?,
            "ctrl-up" => self.ctrl(false)?,
            "key" => self.key(keystroke(rest))?,
            "type" => {
                for c in rest.chars() {
                    let key = match c {
                        ' ' => "space".to_string(),
                        c => c.to_lowercase().to_string(),
                    };
                    self.key(Keystroke {
                        modifiers: Modifiers {
                            shift: c.is_uppercase(),
                            ..Modifiers::default()
                        },
                        key,
                        key_char: Some(c.to_string()),
                    })?;
                }
            }
            "scroll" | "wheel" => {
                let (position, delta) = match (name, numbers()?.as_slice()) {
                    ("scroll", [x, y, dx, dy]) => (
                        point(px(*x), px(*y)),
                        ScrollDelta::Pixels(point(px(*dx), px(*dy))),
                    ),
                    ("wheel", [x, y, lines]) => (
                        point(px(*x), px(*y)),
                        ScrollDelta::Lines(point(0.0, *lines)),
                    ),
                    _ => bail!("{step}: scroll:X,Y,DX,DY or wheel:X,Y,LINES"),
                };
                self.send(PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }))?;
                self.send(PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta,
                    ..Default::default()
                }))?;
            }
            "sh" => {
                let status = std::process::Command::new("sh")
                    .args(["-c", rest])
                    .current_dir(match self.repo.as_str() {
                        "-" => ".",
                        repo => repo.split(',').next().unwrap_or(repo),
                    })
                    .status()?;
                if !status.success() {
                    bail!("{step}: {status}");
                }
            }
            "wait" => {
                let ms: u64 = rest.parse().with_context(|| format!("in {step}"))?;
                // Real time for the server to see a change, and the app's
                // own timers to hear of it.
                let until = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(50));
                    self.cx.advance_clock(Duration::from_millis(50));
                    self.cx.run_until_parked();
                }
            }
            "dark" => {
                // The tab bar's colors come from gpui-component: it follows.
                self.cx.update(kopling_desktop::themes::force_dark);
            }
            "shot" => return self.save(rest),
            "bench" => return self.bench(),
            "bench-panel" => return self.bench_panel(),
            "tab" => {
                let repos: Vec<String> = rest.split(',').map(String::from).collect();
                let k = self.app.clone();
                self.cx.update_window(self.window, |_, window, cx| {
                    k.update(cx, |k, cx| k.open(repos, window, cx));
                })?;
            }
            "back" | "forward" => {
                let way = match name {
                    "back" => NavigationDirection::Back,
                    _ => NavigationDirection::Forward,
                };
                let button = MouseButton::Navigate(way);
                let position = point(px(200.0), px(300.0));
                self.send(PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }))?;
                self.send(PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }))?;
            }
            "notify" => {
                let (title, body) = rest.split_once('|').unwrap_or((rest, ""));
                let notify = kopling_desktop::notifications::Notify {
                    title: title.into(),
                    body: body.into(),
                    repo: None,
                    repos: vec![self.repo.clone()],
                    pull: None,
                };
                self.cx.update(|cx| {
                    let n = kopling_desktop::notifications::next();
                    kopling_desktop::inbox::add(&notify, n, cx);
                });
            }
            "stopped" => {
                let k = self.app.clone();
                self.cx
                    .update(|cx| k.update(cx, |k, cx| k.server_stopped(cx)));
            }
            _ => bail!("unknown step: {step}"),
        }
        self.settle(400)
    }
}

/// A key like `shift-j`: modifiers, each with a `-`, then the key. A
/// `-` alone is the minus key.
fn keystroke(name: &str) -> Keystroke {
    let mut modifiers = Modifiers::default();
    let mut key = name;
    while let Some((first, after)) = key.split_once('-').filter(|(_, a)| !a.is_empty()) {
        match first {
            "ctrl" => modifiers.control = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "cmd" | "super" => modifiers.platform = true,
            _ => break,
        }
        key = after;
    }
    Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: None,
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, repo, rest @ ..] = args.as_slice() else {
        bail!("usage: shot OUT.png REPO [WIDTH HEIGHT] [STEP]...");
    };
    let (w, h, steps) = match rest {
        [w, h, steps @ ..] if w.parse::<f32>().is_ok() => (w.parse()?, h.parse()?, steps),
        steps => (1400.0, 900.0, steps),
    };
    let server = Server::connect()?;
    let text = Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans"));
    let mut cx =
        HeadlessAppContext::with_platform(text, Arc::new(kopling_desktop::icons::Assets), || {
            gpui_kit::platform::current_headless_renderer()
        });
    cx.update(gpui_kit::init);
    // `-` opens no repo: the first page.
    let repos = if repo == "-" {
        Vec::new()
    } else {
        vec![repo.split(',').map(String::from).collect()]
    };
    let mut app = None;
    let window = cx.open_window(size(px(w), px(h)), |window, cx| {
        let view = cx.new(|cx| Kopling::new(Some(server), repos, window, cx));
        app = Some(view.clone());
        cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
    })?;
    let mut shot = Shot {
        cx,
        window: window.into(),
        app: app.context("the window has the app")?,
        repo: repo.clone(),
    };
    // Lets the graph load, then draws until the canvas has fit itself.
    shot.settle(2000)?;
    for step in steps {
        shot.step(step)?;
    }
    shot.save(out)
}
