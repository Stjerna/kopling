//! The tour's steps, and where its box goes. No GPUI.

/// The recipes demo's branch: part 1 shows it against this.
pub const BASE: &str = "main";

/// The file part 1 opens. It's new on the branch, and other files use it.
pub const SCALE: &str = "src/lib/scale.ts";

/// The contract part 2 opens.
pub const CONTRACT: &str = "orders-contract/orders.yaml";

/// What a step points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Nothing: the box sits in the middle.
    Nothing,
    /// A place a view named with `widgets::spot`, like `lsp`.
    Spot(&'static str),
    /// The whole canvas.
    Canvas,
    /// A changed file's card.
    FileCard,
    /// A folder's box.
    DirBox,
    /// A dashed card: a file outside the diff.
    OutsideCard,
    /// The card of this file.
    Card(&'static str),
    /// The functions button on a card.
    Functions,
}

/// The spots a step can point at. Only these are kept while a tour runs.
pub const SPOTS: &[&str] = &[
    "lsp",
    "progress",
    "side:files",
    "reviewed",
    "side:summary",
    "summary-steps",
    "side:filters",
    "standard",
    "grouping",
    "menu",
    "range",
    "steps",
    "repos",
];

/// How a step sets the canvas up before it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    /// Leaves it as it is.
    Nothing,
    /// Part 1's canvas: the branch, nothing open, folders, no filters,
    /// no summary.
    Canvas,
    /// Opens this file, on the branch.
    Open(&'static str),
    /// The canvas, with the summary open. It closes as the step goes.
    Summary,
    /// The canvas, with the filters open.
    Filters,
    /// The canvas, zoomed in on a card's functions button, which shows
    /// only close up.
    Functions,
    /// Uncommitted changes, and a demo file changes a moment later.
    Live,
    /// Closes the open file.
    CloseFile,
    /// Selects this file.
    Select(&'static str),
    /// Selects the first controller outside the diff.
    Server,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub target: Target,
    pub title: &'static str,
    pub text: String,
    pub setup: Setup,
    /// Left out in a build without GitHub.
    pub github: bool,
    /// Offers part 2: **Show me** starts it, **Finish here** goes on.
    pub offers_part2: bool,
}

fn step(target: Target, title: &'static str, text: &str, setup: Setup) -> Step {
    Step {
        target,
        title,
        text: text.to_string(),
        setup,
        github: false,
        offers_part2: false,
    }
}

/// The key that goes with a click to follow a name, and with F to find.
const FOLLOW_KEY: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};

const DONE_TITLE: &str = "That's the tour";

/// Part 1: the recipes app on a branch.
pub fn part1() -> Vec<Step> {
    use Setup as S;
    use Target as T;
    vec![
        step(
            T::Nothing,
            "The tour",
            "This tour walks a small demo app: what changed, and how the changes connect. Press Enter or click Next to go on.",
            S::Canvas,
        ),
        step(
            T::FileCard,
            "File cards",
            "Each changed file is a card. The color on its left edge says what changed: green added, amber modified, red removed. +N −N counts the lines.",
            S::Canvas,
        ),
        step(
            T::DirBox,
            "Folder boxes",
            "Cards sit in folder boxes, nested from the repo root down.",
            S::Canvas,
        ),
        step(
            T::Canvas,
            "Dependencies",
            "An arrow joins a file to the code it uses, like an import. Dashed means only names matched. Solid means a language server confirmed it.",
            S::Canvas,
        ),
        step(
            T::Spot("lsp"),
            "The dependency check",
            "This pill shows a spinner while language servers check the dependencies. Hover it for how many. Click it to see each language's server, or install a missing one.",
            S::Canvas,
        ),
        step(
            T::Spot("progress"),
            "Reading order",
            "The number on each card is its place in the reading order: it starts where the change starts. Click here to open the next file. N and P step through files.",
            S::Canvas,
        ),
        step(
            T::Card(SCALE),
            "Open a file",
            "Click a card to open its file. Here is scale.ts, new on this branch.",
            S::Open(SCALE),
        ),
        step(
            T::Spot("side:files"),
            "The file panel",
            &format!(
                "It lists the changed functions and types, the imports and exports, and the diff. Click a name to jump to the other file. In the code, {FOLLOW_KEY}+click a name to go to where it is defined."
            ),
            S::Open(SCALE),
        ),
        step(
            T::Spot("side:files"),
            "Close-up",
            "Press Z to read the diff first. The panel opens wide, and the canvas shows only this file and the files next to it. Z again shows all.",
            S::Open(SCALE),
        ),
        step(
            T::Spot("side:files"),
            "Blame",
            "The Blame button, above the diff, shows who last changed each line, when, and the commit's message, left of the code. Click it again to hide it.",
            S::Open(SCALE),
        ),
        step(
            T::Spot("reviewed"),
            "Mark it reviewed",
            "Tick Reviewed, or press R, when you're done with a file. The next file opens. Esc closes the file.",
            S::Open(SCALE),
        ),
        step(
            T::Spot("side:summary"),
            "The agent's summary",
            "The agent that made a change can explain it here, with kopling summary or its MCP server. S opens it. Links open the file at those lines, and a flag on a card marks a file to check. Ask for a summary asks your agent to write one.",
            S::Summary,
        ),
        step(
            T::OutsideCard,
            "Outside users",
            "Dashed cards are files outside the diff that use changed code. Language servers find them. Turn them on with Outside users under Show in the filters.",
            S::Canvas,
        ),
        step(
            T::Spot("side:filters"),
            "Errors and warnings",
            "Turn on Findings under Show to see errors and warnings from language servers, on the lines the change added. A card shows how many, like ⚠ 2.",
            S::Filters,
        ),
        step(
            T::Functions,
            "Function view",
            "This button shows the changed functions inside a card. The dependencies then run between functions, not whole files.",
            S::Functions,
        ),
        step(
            T::Spot("summary-steps"),
            "Steps",
            "The agent can split a change into steps, in the order to read them. Click a step to see only its files, and tick it when you're done. . and , go to the next and the previous step, 1 to 9 pick one, and 0 shows them all.",
            S::Summary,
        ),
        step(
            T::Spot("side:filters"),
            "Filters",
            "F opens the filters. Fade or hide files by status, language, folder and more. Reset clears them.",
            S::Filters,
        ),
        step(
            T::Spot("standard"),
            "Standard or Canvas",
            "Standard shows every file's changes on one long page, with the files in a tree. Canvas shows them as cards with their dependencies. V switches. In Standard, B puts old and new code side by side.",
            S::Canvas,
        ),
        step(
            T::Spot("grouping"),
            "Views",
            "B steps through Flow, Folders and Diff: cards along their dependencies, a box per folder, or each card's code.",
            S::Canvas,
        ),
        step(
            T::Spot("menu"),
            "Find a file",
            &format!(
                "Press / and type part of a name, like scl for scale.ts. Enter opens it. It's in the ☰ menu too. To find text in the open file, press {FOLLOW_KEY}+F."
            ),
            S::Canvas,
        ),
        step(
            T::Spot("menu"),
            "Settings",
            "Settings, in the ☰ menu, picks your editor and theme, sets up your coding agents, logs in to GitHub and GitLab, and lists every shortcut. Press ? to open it at the shortcuts.",
            S::Canvas,
        ),
        step(
            T::Spot("side:files"),
            "Comments",
            "With Rex, Herdr, tmux, WezTerm or kitty on this computer, point at a line in the diff and click the + beside it. Your comment goes to the agent session you choose, and its answer shows under it. C lists every thread.",
            S::Open(SCALE),
        ),
        step(
            T::Spot("range"),
            "Branches and commits",
            "Click here, or press G, for the branch graph. Pick a commit, shift-click a second for a range, or click a branch.",
            S::Canvas,
        ),
        step(
            T::Spot("steps"),
            "Step through commits",
            "Walk a range one commit at a time with ◀ ▶, or Shift N and Shift P. The files each commit touched glow.",
            S::Canvas,
        ),
        step(
            T::Nothing,
            "Live updates",
            "On uncommitted changes, the canvas follows along while an agent works. Watch: the tour changes scale.ts now. U opens the history of updates.",
            S::Live,
        ),
        step(
            T::Nothing,
            "Notifications",
            "The bell, at the top right, lists your notifications, like an agent saying its work is ready, or a review you're asked for. Click one to open it.",
            S::Canvas,
        ),
        Step {
            github: true,
            ..step(
                T::Spot("menu"),
                "GitHub",
                "Connect to GitHub or GitLab in Settings, in the ☰ menu, to open pull requests and merge requests, review them, and comment on their lines.",
                S::CloseFile,
            )
        },
        Step {
            offers_part2: true,
            ..step(
                T::Nothing,
                "Links between repos",
                "kopling can also show how changes connect across repos, like a frontend and its services. Take a look?",
                S::Nothing,
            )
        },
        step(
            T::Nothing,
            DONE_TITLE,
            "Press ? for every shortcut. Pick Tutorial in Settings, in the ☰ menu, to take the tour again.",
            S::Nothing,
        ),
    ]
}

/// Part 2: four repos on one canvas, linked through an API contract.
pub fn part2() -> Vec<Step> {
    use Setup as S;
    use Target as T;
    vec![
        step(
            T::Spot("repos"),
            "Several repos",
            "This canvas shows 4 repos: a web frontend, a BFF, a core service and a contract. Each has a chip here and a box on the canvas, in the same color.",
            S::CloseFile,
        ),
        step(
            T::Canvas,
            "API links",
            "Purple arrows join code that consumes an API to the code that provides it, across repos: web → BFF → core. Each is named after the operation, like setStatus.",
            S::CloseFile,
        ),
        step(
            T::Card(CONTRACT),
            "Contracts",
            "Links only come from an OpenAPI contract in one of the repos. Without one there's no link, so two services never link just because their paths look alike.",
            S::CloseFile,
        ),
        step(
            T::Canvas,
            "How code is matched",
            "A route that fits an operation's path and method. Or a method named like its operationId, in a file that uses the contract's types.",
            S::CloseFile,
        ),
        step(
            T::Canvas,
            "Solid or dashed",
            "Solid means strong evidence on both ends, and only one contract fits. Dashed means a weaker match, like a call by name only.",
            S::CloseFile,
        ),
        step(
            T::Spot("side:files"),
            "A changed contract",
            "A contract the diff changed lists its changed operations and schemas, like functions in code.",
            S::Select(CONTRACT),
        ),
        step(
            T::Spot("side:files"),
            "Outside the diff · provides",
            "core's controller didn't change, so it shows as a quiet card. Its panel shows who consumes it, and the code of each endpoint.",
            S::Server,
        ),
        step(
            T::Nothing,
            DONE_TITLE,
            "Open several repos with kopling -r ../web -r ../api, or + Add repo in the top bar. Press ? for every shortcut, and pick Tutorial in Settings, in the ☰ menu, to take the tour again.",
            S::CloseFile,
        ),
    ]
}

/// A part's steps, without GitHub's in a build that hasn't it.
pub fn steps(part: u8, github: bool) -> Vec<Step> {
    let all = if part == 2 { part2() } else { part1() };
    all.into_iter().filter(|s| github || !s.github).collect()
}

/// The buttons under a step.
#[derive(Debug, PartialEq, Eq)]
pub struct Buttons {
    /// **Skip tour**, on the left.
    pub skip: bool,
    pub back: bool,
    /// **Finish here**, on the step that offers part 2.
    pub finish: bool,
    /// The main button's words.
    pub primary: &'static str,
}

pub fn buttons(index: usize, count: usize, step: &Step) -> Buttons {
    let last = index + 1 >= count;
    Buttons {
        skip: !last && !step.offers_part2,
        back: index > 0,
        finish: step.offers_part2,
        primary: if step.offers_part2 {
            "Show me"
        } else if last {
            "Done"
        } else {
            "Next"
        },
    }
}

/// A box on the screen, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn right(&self) -> f32 {
        self.x + self.w
    }

    fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Room around the ring, and between the ring and the box.
pub const PAD: f32 = 6.0;
pub const GAP: f32 = 12.0;
/// The box keeps this far from the window's edges.
pub const EDGE: f32 = 16.0;

/// Of the places a target shows, the first wholly in `view`, else the
/// first that shows at all.
pub fn pick(found: &[Rect], view: Rect) -> Option<Rect> {
    let shows = |r: &&Rect| {
        r.w > 0.0
            && r.h > 0.0
            && r.right() > view.x
            && r.x < view.right()
            && r.bottom() > view.y
            && r.y < view.bottom()
    };
    let inside = |r: &&Rect| {
        r.x >= view.x && r.y >= view.y && r.right() <= view.right() && r.bottom() <= view.bottom()
    };
    let showing: Vec<&Rect> = found.iter().filter(shows).collect();
    showing
        .iter()
        .copied()
        .find(inside)
        .or(showing.first().copied())
        .copied()
}

/// The ring around `r`, with room, kept inside a window `w` by `h`.
pub fn ring_of(r: Rect, w: f32, h: f32) -> Rect {
    let x = (r.x - PAD).max(0.0);
    let y = (r.y - PAD).max(0.0);
    let right = (r.right() + PAD).min(w);
    let bottom = (r.bottom() + PAD).min(h);
    Rect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    }
}

/// Where the box goes, as its top left: below the ring, else above it,
/// else to its right or left. A ring too big for any, like the whole
/// canvas, gets the box inside its bottom edge. No ring: the middle.
pub fn place(ring: Option<Rect>, bw: f32, bh: f32, w: f32, h: f32) -> (f32, f32) {
    let clamp_x = |x: f32| x.max(EDGE).min(w - bw - EDGE);
    let clamp_y = |y: f32| y.max(EDGE).min(h - bh - EDGE);
    let Some(r) = ring else {
        return (clamp_x((w - bw) / 2.0), clamp_y((h - bh) / 2.0));
    };
    let center_x = clamp_x(r.x + r.w / 2.0 - bw / 2.0);
    let center_y = clamp_y(r.y + r.h / 2.0 - bh / 2.0);
    let below = r.bottom() + GAP;
    if below + bh <= h - EDGE {
        return (center_x, below);
    }
    let above = r.y - GAP - bh;
    if above >= EDGE {
        return (center_x, above);
    }
    let right = r.right() + GAP;
    if right + bw <= w - EDGE {
        return (right, center_y);
    }
    let left = r.x - GAP - bw;
    if left >= EDGE {
        return (left, center_y);
    }
    (center_x, clamp_y(r.bottom() - bh - GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn parts_end_as_the_web_ui() {
        let one = part1();
        assert_eq!(one.len(), 29);
        assert_eq!(one[0].title, "The tour");
        assert!(one[one.len() - 2].offers_part2);
        assert_eq!(one.last().unwrap().title, DONE_TITLE);
        let two = part2();
        assert_eq!(two.len(), 8);
        assert_eq!(two[0].target, Target::Spot("repos"));
        assert!(two.last().unwrap().text.starts_with("Open several repos"));
    }

    #[test]
    fn github_steps_only_with_github() {
        assert_eq!(steps(1, true).len(), 29);
        let without = steps(1, false);
        assert_eq!(without.len(), 28);
        assert!(without.iter().all(|s| s.title != "GitHub"));
        assert_eq!(steps(2, false).len(), 8);
    }

    #[test]
    fn every_spot_is_known() {
        for s in part1().iter().chain(part2().iter()) {
            if let Target::Spot(name) = s.target {
                assert!(SPOTS.contains(&name), "{name}");
            }
        }
    }

    #[test]
    fn buttons_as_the_web_ui() {
        let all = part1();
        let first = buttons(0, all.len(), &all[0]);
        assert_eq!(
            first,
            Buttons {
                skip: true,
                back: false,
                finish: false,
                primary: "Next"
            }
        );
        let offer = all.len() - 2;
        let b = buttons(offer, all.len(), &all[offer]);
        assert!(!b.skip && b.back && b.finish);
        assert_eq!(b.primary, "Show me");
        let last = all.len() - 1;
        let b = buttons(last, all.len(), &all[last]);
        assert!(!b.skip && b.back && !b.finish);
        assert_eq!(b.primary, "Done");
    }

    #[test]
    fn picks_the_first_wholly_in_view() {
        let view = rect(0.0, 0.0, 100.0, 100.0);
        let half = rect(-20.0, 10.0, 40.0, 10.0);
        let whole = rect(30.0, 30.0, 10.0, 10.0);
        let away = rect(300.0, 30.0, 10.0, 10.0);
        assert_eq!(pick(&[half, whole], view), Some(whole));
        assert_eq!(pick(&[away, half], view), Some(half));
        assert_eq!(pick(&[away], view), None);
        assert_eq!(pick(&[rect(5.0, 5.0, 0.0, 4.0)], view), None);
    }

    #[test]
    fn ring_stays_in_the_window() {
        let r = ring_of(rect(2.0, 10.0, 50.0, 20.0), 100.0, 100.0);
        assert_eq!(r, rect(0.0, 4.0, 58.0, 32.0));
        let r = ring_of(rect(80.0, 90.0, 50.0, 20.0), 100.0, 100.0);
        assert_eq!(r, rect(74.0, 84.0, 26.0, 16.0));
    }

    #[test]
    fn box_goes_below_above_beside_or_inside() {
        let (w, h) = (1000.0, 800.0);
        // No ring: the middle.
        assert_eq!(place(None, 340.0, 200.0, w, h), (330.0, 300.0));
        // Below, centered under it.
        assert_eq!(
            place(Some(rect(400.0, 10.0, 200.0, 30.0)), 340.0, 200.0, w, h),
            (330.0, 52.0)
        );
        // No room below: above.
        assert_eq!(
            place(Some(rect(400.0, 700.0, 200.0, 30.0)), 340.0, 200.0, w, h),
            (330.0, 488.0)
        );
        // Tall: to its right, kept in the window.
        assert_eq!(
            place(Some(rect(10.0, 10.0, 200.0, 780.0)), 340.0, 200.0, w, h),
            (222.0, 300.0)
        );
        // Tall and on the right: to its left.
        assert_eq!(
            place(Some(rect(600.0, 10.0, 390.0, 780.0)), 340.0, 200.0, w, h),
            (248.0, 300.0)
        );
        // The whole window: inside its bottom edge.
        assert_eq!(
            place(Some(rect(0.0, 0.0, 1000.0, 800.0)), 340.0, 200.0, w, h),
            (330.0, 584.0)
        );
        // Near the edge: kept 16 from it.
        assert_eq!(
            place(Some(rect(0.0, 10.0, 20.0, 20.0)), 340.0, 200.0, w, h),
            (16.0, 42.0)
        );
    }
}
