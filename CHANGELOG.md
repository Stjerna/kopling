# Changelog

Each release lists what was added, changed or removed. The release
script copies the section for the tag into the release notes, and
stops if there is none.

## v0.60.0

### Changed

- The list to choose where comments go shows every open agent session,
  not only those in the repo. The repo's own come first, and one from
  elsewhere shows its folder.
- When a terminal doesn't answer, that list says so, like **Couldn't
  read tmux**.

## v0.59.1

### Fixed

- Cards on the canvas have the same space on the left and right. Before,
  most text and the change bar sat a bit too far to the right.

## v0.59.0

### Added

- **Settings › Code**: how code shows.
  - **Font** and **Size**. The size counts in a file's diff; cards on the
    canvas grow with the zoom.
  - **Tab width**, from 1 to 16 columns.
  - **Ignore whitespace** leaves out changes that are only spaces or
    tabs. A file with no other change says **Only whitespace changed**.
- **Settings › Standard view › Fold big files over**: how many changed
  lines a file can have before it starts folded. 0 folds none.
- **Settings › Canvas**, with **Direction** and **Zoom to the picked
  card**, which was under General.
- A notification when someone approves your pull request or merge
  request, or asks for changes. Turn it off in **Settings ›
  Notifications › Someone reviewed your change**.
- Notifications under the bell stay after a restart, with what you read.
- What came while kopling was off is under the bell at the next start,
  with one system notification for all of it.

### Changed

- **Open on GitHub** in a notification's right-click menu opens GitLab
  merge requests on GitLab.
- Changing the canvas's **Direction** turns every open tab at once.
- Cards on the canvas have no colored left edge. A new, deleted or
  renamed file says so in a word; one that only changed says nothing.
  Comments, picked rows and warnings have no colored edge either.
- One dialog shows at a time. Connecting to GitHub or GitLab, or cloning,
  takes the place of Settings, the setup or **Open a repo**, and goes back
  to it.
- Settings say less: a hint only where the name isn't enough, and the
  default when you hover **Reset to default**.
- In the Comments panel, a click anywhere on a comment goes to its line.
- Your pull requests and repos show together, once both have loaded.
  They stay while they load again, or while you change the filters.
- **Unchanged links** in the filters is now **Unchanged dependencies**.
- Counts of 0 don't show. The number of files and changed lines isn't in
  the top bar in the Standard view: it is over the file tree.
- Buttons keep their width when their words change.

### Fixed

- **Connect to GitHub…** in Settings opened behind Settings from the
  start page.

## v0.58.0

### Changed

- The tour also shows side by side in the Standard view, and how to find
  text in a file.

## v0.57.0

### Added

- **Filters › Direction**: let dependencies on the canvas run **Top to
  bottom** instead of **Left to right**, in Flow and Folders. Your choice
  is kept.

### Changed

- Lines on the canvas run straighter: a file with one parent lines up
  with it, so a chain of files is one straight line, and a file sits in
  the middle of the files it uses. In very dense changes, some lines
  still bend to save room.

### Fixed

- On a Mac, you can pan with two fingers, pause, and pan another way
  without lifting them. Before, the canvas zoomed after the pause.

## v0.56.0

### Added

- **Side by side** in the Standard view: old code on the left, new code
  on the right. Switch with **Unified | Side by side** in the top bar,
  or press B. It keeps your pick.
  - Selecting text takes one side only.
  - New and deleted files stay in one column, and so does a narrow
    window.
- In a changed line, the words that changed stand out. Not when most of
  the line changed.
- More in the Standard view:
  - ⌘F (Ctrl+F on Linux) finds text in every file, also in folded ones.
  - **Fold all** and **Open all**, over the file tree.
  - The tree and the file headers show how many open comments a file
    has. The tree marks new, deleted and renamed files, and a renamed
    file's header has its old name.
  - A big file that starts folded says why, with a **Show diff** button.
- **Settings › Tutorial › Run setup again** shows the first-run setup
  once more.

### Changed

- The first-run setup shows who is logged in to GitHub and GitLab, with
  a button to connect the ones that aren't. Before, it left GitLab out,
  and offered to connect GitHub also when you were logged in.

### Fixed

- In the Standard view:
  - J, K, Page Up and Page Down scroll when a folded file is at the
    top, and no longer stop short where the next file starts.
  - Clicking a folded file in the tree opens it.
  - **← Back** goes to the line you left, also when you folded a file
    in between.
  - A file that ⌘+click opened from outside the change stays when the
    list of changed files changes, like while an agent works.
  - A file's code is as wide as its header, with one border around both.
  - R folds a file that you opened by hand.

## v0.55.0

### Added

- Two new dark themes in **Settings › Theme**, with more than colors:
  - **Christmas**: snow falls behind the cards and lies on top of them,
    a string of lights hangs under the top bar, and the progress bar is
    a candy cane.
  - **Pride**: the flag's stripes under the top bar, and the lines
    between cards and the progress bar in its colors.

### Changed

- `kopling update` installs only releases signed with kopling's own key.
  If the signature is missing or wrong, it installs nothing and says why.
- In a pull request that kopling checked out to its own folder, language
  servers stay off until you pick **Turn on** in the top bar's list.
  They can run code from the project, so opening a stranger's pull
  request could run its code before.

## v0.54.0

### Added

- The **Standard** view: every changed file on one long page, like a
  pull request on GitHub, with no canvas. Switch with **Standard |
  Canvas** in the top bar, or press V.
  - On the left, the files in a tree by folder. Click a file to go to
    it. Drag the tree's edge to make it wider, and double-click the
    edge to reset it.
  - Each file has a header that stays at the top while you read it,
    with **Blame**, **Whole file**, open in editor and **Reviewed**.
    Click the name to fold the file.
  - Reviewed files and files with more than 400 changed lines start
    folded.
  - ⌘+click (Ctrl+click on Linux) a name to go to where it is defined.
    A file outside the change opens on the page, with ✕ to close it.
    **← Back**, or the mouse's back button, goes back.
  - Comments, notes, find in file (⌘F), N, P and R work as in the file
    panel.
- **Settings › Standard view › File order**: list the files folder by
  folder, or in reading order, where the change starts first.

### Changed

- New users start in the Standard view. If you used kopling before,
  you keep the canvas until you switch.

## v0.53.0

### Added

- Right-click the reviewed count in the top bar: **Mark all reviewed**,
  or **Mark all not reviewed**.
- A default agent and terminal for comments, in **Settings › Agents ›
  Default for comments**. Pick one of each, like Claude Code in tmux.
  Then a canvas's comments and summary go to a new session of it,
  which opens with your first comment. You can still pick another
  session in the canvas.

### Changed

- **Recent** on the start page lists the canvases you opened, not
  single repos. A canvas of several repos is one row, and opens them
  together again.
- On a canvas of several repos, the chip in the top bar of the open
  file's repo is lit.
- No notification asks for a review of a pull request that a tab shows
  already.

### Fixed

- Pi now shows in Rex, also when it runs under `node`, like with a
  Copilot subscription. Before, its sessions weren't found.
- A new agent session in tmux now starts when your shell is fish.
  Before, kopling couldn't find it and the comment didn't go.
- When a new agent asks something first, like whether to trust the
  folder, your comment waits until you answer in tmux, WezTerm or
  kitty. Before, the comment could answer it, and close Claude Code.

## v0.52.0

### Added

- ⌘+click (Ctrl+click on Linux) on an API call in the diff goes to the
  code that serves it, also in another repo on the canvas. It works on
  a `fetch` route, a generated client's method, and a declarative
  client's method, like `@Put` over `fun setStatus`. When several places
  serve it, a list opens to pick from. **← Back** returns.
- The diff shows the lines it hides around each change: arrows show 20
  more above or below, and ↕ shows them all.
- **Open a tab when a change is ready**, in **Settings › Notifications**:
  when an agent says its change is ready, the app opens it in a tab in
  place of the notification.

### Removed

- **Open here** on a change's header in the diff. Right-click a line to
  open it in your editor.

### Fixed

- Clicks on the notifications list no longer reach what is under it.

## v0.51.0

### Added

- GitLab merge requests, on gitlab.com and your own GitLab server. Log
  in under **Settings › Accounts**, through GitLab's CLI,
  `glab`. Then a GitLab repo's range picker has a **Merge requests**
  tab. Open one to see its changes, with live refresh as commits come.
- On a merge request: **Review** to approve it or comment, and line
  comments in the diff, with answers and **Resolve**.
- **Open on GitLab** in the right-click menus of commits, branches and
  tags, for repos on GitLab.
- The home screen lists your GitLab merge requests and projects next to
  GitHub's, with approvals and pipelines. Clone a project from there.
- A notification when someone asks for your review of a merge request.
- Emoji on GitLab line comments.
- **Open together** works for merge requests too: a second one of the
  same project opens from a worktree.

### Changed

- Settings › **GitHub** is now **Accounts**: your GitHub and GitLab
  logins, worktrees and the clone folder.

### Fixed

- The clone dialog no longer suggests a folder inside kopling's own
  worktree folder.

## v0.50.0

### Added

- kopling's source is now public, in
  [Stjerna/kopling](https://github.com/Stjerna/kopling), from this
  release on. It is source available under the Functional Source
  License (FSL-1.1-ALv2): you may read, use and change it, but not use
  it to make a product that competes with kopling. Each release's code
  becomes Apache-2.0 two years after it comes out. Issues are welcome;
  pull requests are not taken.
- **Settings › About** has **Third-Party Licenses**: the libraries
  kopling is built with, and their licenses.
- The download holds `LICENSE.md` and `THIRD_PARTY_LICENSES.txt`.

### Fixed

- Language servers and git keep working after an internal error. Before,
  every later request failed until the server restarted.

## v0.49.0

### Changed

- The reading order starts where the change starts, and goes on into
  the code it uses. In **Flow** the card numbers now run left to right.
  A test still comes right after its code, and docs and config still
  come last.
- In **Flow**, files with the same name show their folders, like
  `github/pulls.rs` and `tests/pulls.rs`.
- A flagged file in the **Summary** ticks itself once you mark the file
  reviewed.
- The canvas fits itself again when the Summary, Filters or another
  side panel opens or closes.
- **Comments** and **History** always show in the top bar, at 0 too, so
  the buttons next to them stay in place.
- **Restart Server** and **Stop Server…** moved from the ☰ menu to
  **Settings › About**, with the server's port.
- With no summary yet, **Ask for a summary** is the main button.
- Cards have a clearer edge in dark themes.

### Fixed

- **Open a repo** keeps its buttons on one row.
- **Filters** says to open a file under **Focus**, instead of an empty
  heading.
- The **?** after a name says what it means when you point at it: no
  language server has checked that dependency.
- Long types in a file's field table are cut to fit, instead of running
  past the panel.
- No section name wraps in **Settings**.

## v0.48.0

### Changed

- Scrolling the open file with the keys is smooth now: **↑**, **↓**,
  **J**, **K**, **Page Up**, **Page Down**, **Home** and **End** glide
  instead of jumping. Hold a key to keep moving.
- The arrow keys pan the canvas smoothly too.

## v0.47.0

### Added

- Pick several pull requests on the start page: **Ctrl+click** (⌘+click
  on a Mac) adds one, **Shift+click** adds a run. A bar shows how many
  you picked.
- **Open in new tabs** opens each picked pull request in a tab of its
  own. **Open together** puts them all on one canvas.
- Two pull requests from the same repo can share a canvas. The second
  one opens from a worktree that kopling makes for it. Worktrees not
  opened for 14 days are removed.
- **Settings › GitHub** lists these pull request worktrees, with
  **Remove** for each and **Remove all**. One with changes in it asks
  before it goes, and **Remove all** leaves it.

## v0.46.0

### Added

- **Settings › About** shows the version and that kopling is in open
  beta. It has **Check for Updates…**, **Report a Bug…**, **Open Logs**
  and **Quit kopling**.
- On a Mac, the kopling menu has **About kopling**, and a row with the
  version that says open beta. The menu bar icon's menu says open beta
  too.

### Changed

- A gear next to the bell opens Settings, on every tab. The start page
  no longer has a **Settings** button or a **Kopling** heading.

## v0.45.0

### Changed

- A new app icon: a **k** that splits into two arms, with a red dot and
  a green dot. The Mac menu bar icon is the same k.
- The list of where a name is used (**⌘+click** on a definition) is
  quieter. It no longer shows notes about the language server, and
  other files sit under **Elsewhere**. An empty list says **No uses**.

## v0.44.0

### Added

- **Cmd+F** (Ctrl+F on Linux) finds text in the open file, like a
  method or a variable. Every match is marked, and the one you're on
  stands out. **Enter** or **↓** goes to the next, **Shift+Enter** or
  **↑** to the one before, **Esc** closes. Lowercase finds any case; a
  capital letter makes case count. With no file open, it finds a file.

### Changed

- Closing the Summary panel shows all files again. A step you picked
  no longer stays on. Picking a step with **1**–**9** or **.** opens the
  panel.

## v0.43.0

### Added

- **Cmd+click** (Ctrl+click on Linux) now follows a type, like a struct
  or class, to its file even when the change didn't touch that file.
  The file opens whole in the diff panel, at the type, with
  **← Back**. It doesn't show as a card on the canvas.
- The mouse's Back and Forward buttons go back and forth between that
  file and the one you came from.

## v0.42.0

### Added

- **Open logs** has a new **Agents** tab. It shows what happened when
  agents used kopling's tools, like a tool that failed.
- The logs now say more when something goes wrong:
  - A crash of the app is in the app's log.
  - Each log starts with kopling's version and your system.
  - Language servers: one that is missing, crashes or takes too long.
  - GitHub requests that fail.

### Changed

- When you pick an agent, a terminal that isn't running is no longer
  offered. Errors from the agent list now go to the log, not in red in
  the picker.

## v0.41.0

### Changed

- In the **Summary** panel, a pull request's text from GitHub now sits
  in a card of its own, apart from kopling's summary.
  - The card is folded: it shows the number, the author and the title.
    Click its top row to read the description.
  - **On GitHub** opens the pull request's page.
  - kopling's summary has a small **kopling summary** label under the
    card.

## v0.40.0

### Added

- The agent can split a change into **steps**, in the order to read
  them. Each step has a title, one line on why, and its files. They
  show in the **Summary** panel, top to bottom.
  - Click a step to see only its files on the canvas. Its first file
    opens. Click it again, or press **0**, to see the whole change.
  - **.** goes to the next step, **,** to the previous one. **1** to
    **9** pick one. The panel scrolls to show the picked step.
  - A step ticks itself off once you have reviewed all its files.
    **Shift+R** ticks the picked step off, or takes its tick off.
  - Cards are numbered step by step. Files no step names are listed
    under **Not in any step**.
- Steps can have short **notes** on the lines that matter.
  - They show under their lines in the diff, numbered like **2.1**,
    and on the cards of the **Diff** view. Click a note's number to fold
    it. **Notes** over the diff hides them all.
  - Each step lists its notes in the **Summary** panel. Click one to
    open its file at that line.
  - Once the code changes, a note moves with its line. A note whose
    line is gone says **line gone**.
- When an agent saves a summary, kopling tells it what doesn't fit the
  change: files with no changes, steps on lines that didn't change, and
  notes on lines the diff doesn't show. The agent can then fix it.
- **Show › Tests** in the filters hides tests, fixtures, mocks and
  stories from the canvas, or shows them again.
- Right-click menus on cards, folder boxes, lines of code, tabs, repo
  names, comments, notifications, pull requests, commits, branches and
  file links. Each lists what you can do there, like open, review,
  comment, copy or close.
- GitHub threads in the diff can be resolved, and opened again.
- A dot by each pull request shows how its CI checks stand.
- A **Suggest** button on a comment puts the line in the text as a
  suggested change. Suggestions show green, under a label.
- `set_summary` (MCP) and `kopling summary set --json` take steps and
  notes, and `kopling summary` prints them.

### Changed

- The **Summary** panel opens on the left of the canvas in the desktop
  app: steps on the left, the canvas in the middle, the file on the
  right. Esc closes it first, as the leftmost panel.
- **L** and **H** open the next and previous file, as **N** and **P**
  do. With a file open, **→** and **←** do too. They no longer scroll
  the code sideways: use the trackpad.
- kopling asks agents to write summaries and answers in plain English:
  short sentences and common words. Run `kopling agent setup` again to
  update the text it wrote for your agents.

### Removed

- **Parts** in the desktop app, with its switch under **Show**. Steps
  take their place.

## v0.39.0

### Added

- **⌘+click** (Ctrl+click on Linux) on a type the open file defines,
  like a struct, class or enum, goes to where it is defined. Click the
  type's own definition to list where it is used.
- Your comments can go to agents running in **tmux**, **WezTerm** and
  **kitty**. These terminals can't tell when an agent is busy, so
  kopling sends right away. For kitty, turn on its remote control.
- A refresh button by **Waiting for your review** on the home screen
  loads your pull requests again.

### Changed

- Esc closes the side panels one at a time, starting with the one on
  the left. Before, it only closed the open file.

## v0.38.0

### Added

- **⌘+click** (Ctrl+click on Linux) on a name where the open file
  defines it lists where it is used: first in this change, then in
  other files. Each row shows the file, the line and its code, and
  whether the line was added, removed or left alone. Click a row, or
  press Enter, to go there, with a way back. The arrow keys move and
  Esc closes. With only one use, it goes straight there.

### Changed

- When an agent opens kopling, your comments on that tab go to that
  agent. You no longer have to connect it first. You can still pick
  another agent, or disconnect.
- The commit and approve buttons show their shortcut, **⌘↵**
  (Ctrl+↵ on Linux), on the button itself.

## v0.37.1

### Fixed

- On macOS, agents running in Rex show up when you start kopling from
  Finder or the Dock. Before, kopling only found Rex when started from
  a terminal.

## v0.37.0

### Added

- Lines show the names they carry again, in Flow and Folders. Pick a
  file, or point at a line, to see them. Names the file added are
  green. A short line shows as many names as fit, or just how many
  there are. Point at a line to see all its names on it.
- **Names on lines** in the filters: show names on every line
  (**Always**), only on the open file's lines and the line under the
  mouse (**On focus**, the default), or on none (**Off**).
- **Show › Unchanged links** in the filters: turn it on to see links
  where none of the names used changed.

### Changed

- Lines between files, and the files under **Imports** and **Exports**,
  now only show names the change touched. Links where nothing used
  changed are hidden, unless **Show › Unchanged links** is on. The cards
  stay where they are either way.

## v0.36.0

### Added

- **Clear all** in the pull request filters turns every filter off at
  once.
- **Settings › Prompts**: change the whole text kopling sends to your
  agent, for **Ask for a summary**, a comment, and a reply. Each is a
  template: kopling fills in names like `{comment}` and `{command}`.
  Yours are kept in `agent-prompts/` in the config folder, and **Reset
  to kopling's own** goes back.
- **Your own commands** in **Settings › Agents**: if you start an
  agent with a wrapper of your own, like `acme-claude` for Claude Code,
  type it there. kopling finds the agent by it in Rex, opens new
  sessions with it, and sets it up through it.
- **⌘+Enter** (Ctrl+Enter on Linux) in the review dialog approves the
  pull request.
- **Check for Updates…** in the Mac's kopling menu: gets the newest
  kopling now, instead of waiting for the daily check.

### Changed

- Agents now write short summaries: one line on what changed, then a
  few bullets with only what you must look at. Run `kopling agent
  setup` again to update their instructions.
- Pull requests you opened have a card of their own, under
  **Waiting for your review**. The filters sit on the review card,
  since they only narrow review requests.
- The button that sends a comment to your agent now says **Ask agent**
  instead of **Comment**. On a pull request, the comment that posts on
  GitHub still says **Comment** when no agent is set up.

### Fixed

- The answer from pi or Codex running in Rex shows on the comment's
  thread. Before, it stayed in the agent's pane.
- opencode's answers show on the thread too, in Rex and Herdr. Before,
  kopling never read them.

## v0.35.0

### Added

- A short setup the first time the desktop app opens: the theme and
  editor, GitHub, and your coding agent, then an offer of the tour.
  Each step has a safe default, and **Skip setup** or Esc ends it on
  any step. It shows once.
- **Settings › Agents**: Claude Code, Codex, opencode and pi, each
  with **Set up** or **Remove**, and **Show changes** to see what
  setup writes. The same as `kopling agent setup`, from the app.
- After an update, with no agent set up, a card in the corner offers
  to set one up. It shows once.

### Changed

- On a fresh install, the GitHub prompt and the tour's "New to
  kopling?" card are part of the setup, not pop-ups of their own.
- The tour shows close-up (**Z**), **Blame**, errors and warnings
  (**Findings**) and the bell. Its Settings step mentions agents, not a
  model, and its first step is called "The tour".

## v0.34.0

### Removed

- File roles. The **Roles** view, the role strip, the **Role** filter,
  the role tag on each card and the **Roles** section in Settings are
  gone. So are `kopling roles` and its `check`, `explain` and
  `defaults` commands. kopling no longer reads `roles.toml` files: you
  can delete them. **B** now steps through Flow, Folders and Diff. A
  view saved in Roles opens in Flow.

### Changed

- Tests still stay close to the code they test, and still say
  **Tests invoice.go**. A file is a test by built-in path rules, like
  `tests/` or `*_test.*`, which can no longer be changed.

## v0.33.0

### Added

- In the desktop app, each comment goes straight to a coding agent: a
  Claude Code, Codex, opencode or pi session in a Rex or Herdr pane.
  Choose the session the first time, or open a new one; the tab keeps
  it. A reply goes alone to the session that has the thread, or with
  the whole thread to one that doesn't. While the agent works, the
  thread shows it, with **Stop waiting**, and nothing else goes to it.
  Its answer comes back as a reply. You resolve the thread.
- The desktop app's **Summary** panel takes comments on the whole
  change, sent to the same agent or another.
- **Open that session again** resumes the session a tab talked to, in a
  new pane, once it isn't running.
- **Ask for a summary** in the desktop app's Summary panel asks the
  summary's agent to write one with `kopling summary`. It waits like a
  comment does, with **Stop waiting**.

### Changed

- The desktop app's own comments show only with Rex or Herdr on this
  computer, and only those sent to an agent. Older ones stay in the
  file. **Edit** is gone from its threads.
- `kopling agent setup` tells agents that comments come as prompts,
  instead of to wait with `kopling comments wait`.

### Removed

- `kopling comments`, with `wait`, `reply`, `resolve` and `unresolve`,
  and the MCP tools `list_comments`, `reply_comment` and
  `resolve_comment`.
- Models: kopling no longer calls a model itself. Gone are **Write a
  summary…** and **Ask the model**, Settings › **Model** and
  **Prompts**, **What was sent** for a model's answer, and `kopling
  summarize`, `kopling prompt` and `kopling copilot`. `model` in
  settings.json, `prompts/`, `sent/` and `copilot.json` are no longer
  read. Ask your agent for a summary
  instead.
- The web UI. kopling opens repos in the desktop app, and starts it when
  it isn't running, so `--browser` and `"desktop_app"` in settings.json
  are gone. `--no-open` only starts the server. On Linux, a notification
  clicked with the app closed starts it. Building kopling no longer needs
  Node.js.

## v0.32.0

### Added

- A **Filters** button on the desktop app's **Pull requests** card, for
  review requests. Show only the ones asked of you, not of your team.
  Hide drafts. Pick authors in the **Authors** menu to show only theirs,
  or to hide them. Review request notifications follow the same filters.

### Changed

- Each pull request in the desktop app says "opened N days ago", always
  in days, after when it was last updated.

## v0.31.0

### Added

- **Blame** in the desktop app: on each card in the Diff view, and next
  to **Whole file** in a file's diff. Click it to see who last changed
  each line, when, and the commit's message, in a column left of the
  code. Lines not committed yet say so. Click again to hide it.
- A bell at the end of the desktop app's tab bar lists your
  notifications, newest first. Click one to open what it is about, as
  with the system notification. A red number shows how many are unread.
- On macOS, the same red number shows on kopling's icon in the Dock.

### Removed

- The **Close-up** button in the desktop app's file panel. **Z** still
  turns close-up on and off.
- Words on the buttons in the desktop app's top bar, which show an icon
  now, with the words when you hover them: the dependency pill (its
  color says how the check went), **Summary** (with no count),
  **Comments**,
  **History**, **Review #12** (now the pull request icon and #12), and
  **n of m reviewed** (now "n/m").
- Explanations in the desktop app where a list is empty, or under a
  title. It says only what is there, like "No comments", "No updates",
  "No summary" or "No other worktrees". The dependency list no longer
  explains solid and dashed lines.
- More words in the desktop app, for a calmer screen:
  - **Open in editor…** and **Discard…** in the file panel are icons
    now, and the status and line counts left its header.
  - "File 1 of 12" in the bar over a file, unless you picked a part:
    the top bar counts already.
  - The notes under the progress of a summary, an answer or a clone.
  - Hover notes are short, like "Next file (N next, P previous, R
    reviewed)".
  - Titles in the file panel, the filters and What's new are no longer
    in capitals.
  - The tab bar's **+** and the ☰ menu are icons, like the rest.
- "New to kopling?" shows once, even when you don't answer it.
- The **Live** switch in the desktop app. Live mode is always on now.
  The top bar says **Reconnecting…** only when the connection to
  kopling is lost.

## v0.30.2

### Removed

- Help text the desktop app showed all the time:
  - the click and key help above the branch graph's commit list
  - "Click a repo to open it…" at the bottom of the start page
  - "Click a worktree to pick it…" at the bottom of the worktree list
  - the note under **Exported to** in the filter panel

### Changed

- In the filter panel, "Open a file to see only the files near it." now
  shows when you hover over **Focus**, not under it.

## v0.30.1

### Removed

- The hint in the desktop app's commit bar, "Pick a commit, or use ◀ ▶,
  to see the changes in the order they were made." The bar is quieter
  when no commit is picked.

## v0.30.0

### Added

- **Close-up** in the desktop app: the canvas shows only the open file
  and the files it links to, and the file panel opens wide. Open
  another file and the canvas follows. The button in the file panel's
  header, or **Z**. Not in Diff, which has no file panel.
- **Zoom to the picked card**, under Settings › General in the desktop
  app. On by default. Off, picking a card only moves the view when the
  card is out of sight. The `auto_zoom` setting.
- On a Mac, Ctrl and the mouse wheel scroll the canvas up and down. ⌘
  and the wheel still zoom.

### Changed

- In the desktop app's Diff view, picking a card zooms in until its code
  fills the width, from a few lines above its first change. Before, the
  view fit the card and every card it links to, too small to read.

## v0.29.1

### Fixed

- Clicking the notification that asks for your review of a pull request
  opens that pull request in the desktop app, in a new tab. Before, it
  opened only its repo, or nothing when the repo wasn't cloned. Now
  kopling asks to clone the repo first.

## v0.29.0

### Added

- A **Settings** button on the desktop app's new tab page, at the top
  right.
- Pick the folder the desktop app's new tab page lists under **On this
  computer**: **Start here** next to the folder's path, or **Find repos
  in** under Settings › General. The `repos_dir` setting.
- The desktop app's **Open branches** list shows how far each branch is
  behind the default branch (`↓3`), next to how far it is ahead.
- **Stop Server…** in the menu bar icon's menu on a Mac. It asks first.

### Fixed

- On the desktop app's new tab page, the wheel over a list that scrolls
  scrolls the list, not the page too. The pull requests list now scrolls
  on its own once it is long.
- On a Mac, **⌘T** and **⌘O** open the desktop app's window when none is
  open.

## v0.28.2

### Fixed

- Settings opens in the desktop app with no repo open: from a new tab,
  from the menu bar icon's **Settings** on a Mac, and with **Ctrl+,**
  (**⌘,** on a Mac). Before, it opened only in a repo's tab.

## v0.28.1

### Fixed

- On a Mac, the desktop app shows in Spotlight, Launchpad and Finder. It
  is installed as `Kopling.app` in `~/Applications` now, not in
  `~/.local/bin`, which Spotlight skips. An app installed there before
  moves over by itself the next time kopling runs.

## v0.28.0

### Added

- The desktop app has a menu bar on macOS: kopling, File, Edit, View,
  Window and Help, with each command's shortcut where it has Cmd, Ctrl
  or Alt. Edit's Cut, Copy and Paste work in text fields, and Copy copies
  the text you selected elsewhere too.
- kopling's icon in the macOS menu bar, on the right, while the desktop
  app runs: whether the server runs and on which port, the app's and
  the server's versions, your tabs, and Show kopling, Settings, Restart
  Server, Open Logs and Quit. A dot shows when a notification came while
  you were in another app.
- `kopling ready`, and the MCP tool `ready_for_review`: an agent says its
  work is ready for review. You get one notification for all the repos
  it changed; clicking it opens them together on one canvas.
- `kopling agent setup`: tells Claude Code, Codex, opencode and pi about
  kopling, once, for every project. It adds kopling's MCP server, and
  instructions to always say when the work is ready for review.
- Notifications from your system when something needs you, with no tab
  open: an agent answered or resolved your comment, a change is ready
  for review, or someone asked for your review on GitHub. Clicking one
  shows its repo, if it is on this computer: on its tab in the desktop
  app when that runs, else in the browser. On macOS the desktop app
  shows them, from `Kopling.app`. Ready for review and review requests
  are on at first: turn each on or off in Settings → Notifications.
- Follow a name in the **Diff** view: hold **Ctrl** (**⌘** on a Mac) and
  click a function, component or other name on a card. The view glides
  to the row that defines it, and the row flashes. If the card doesn't
  show that row, it shows its whole file first. **Alt+←**, or the
  mouse's back button, glides back. In the browser and the desktop app.
- Findings: errors and warnings from the language servers, on the lines
  the change added. Turned on, a card shows how many, like `⚠ 2`, and lists them
  on hover. The file panel and the Diff view's cards show each one
  under its line. In the browser and the desktop app. Problems in code the change didn't
  touch are left out, and so are hints.
- `kopling findings` lists them, with `--json` too, and the MCP tool
  `list_findings` does the same for agents, so they can fix what they
  caused before you look. `--print` shows them under each file.
- **Findings** and **Parts** under **Show** in the filter panel turn
  each on or off. Both start off. The choice is kept in
  `settings.json`, for the browser and the desktop app.
- Drag a tab in the desktop app to put it somewhere else in the bar.
  The other tabs make way as it goes, as in Safari.
- The **Summary** panel shows a pull request's title, author and
  description from GitHub on top, above kopling's own summary, with a
  link to it. The notes a template leaves are left out. On a pull
  request, the **Summary** button shows even with no summary yet. In
  the browser and the desktop app.

### Changed

- The browser canvas gets no new features: new work goes into the
  desktop app only. The browser canvas will be removed in a later
  release. It still works until then.
- Closing the desktop app's window on macOS leaves the app running in
  the menu bar, as Mac apps do: the menu bar icon, the Dock icon, a run
  of `kopling app` or a notification opens the window again. **⌘Q**
  quits. Before, the app lingered with no window, and `kopling app` and
  notifications didn't open one.
- On a Mac, the desktop app's tabs sit in the title bar, beside the
  close, minimize and full-screen buttons. Drag the bar's empty space
  to move the window, and double-click it to zoom.
- Parts no longer show by themselves on a big change: turn them on with
  **Parts** under **Show**. While they are off, cards are numbered in
  plain reading order, not part by part.
- Outside users start off: turn them on with **Outside users** under
  **Show**. The choice is kept in `settings.json` for every range, in
  place of showing them when there are 30 or fewer.
- Every switch under **Show** is always listed, with its count, even
  when it is 0.
- Clearer lines in the **Diff** view, in the browser and the desktop
  app:
  - Lines run under the cards, so the code stays readable. The lines of
    the picked card, or of the row under the pointer, come on top.
  - A dot marks each row a line starts or ends at. Point at a row to
    light up its lines and the rows at their other ends.
  - A line to a row the card doesn't show is dotted. Click it to show
    that file whole, and the line moves to its row.
  - A line to a card on its left, or in the same column, leaves by the
    side that faces it, instead of looping round the canvas.
- The desktop app works when you open it from Finder, Spotlight or the
  Dock on macOS. It starts the server with your login shell's `PATH`, so
  GitHub, Homebrew tools and language servers are found, and the server
  no longer turns every request away when `lsof` isn't on its `PATH`.

## v0.27.0

### Added

- Start, restart and stop kopling's server from the desktop app.
  "Canvas stopped" has a **Start server** button. The ☰ menu shows the
  server's port, with **Restart server** and **Stop server…**. Stop
  asks first, as browser tabs close too.
- `kopling restart` restarts the background server with your current
  settings, on the same port. Open tabs reload by themselves.
- **Open branches** at the top of the branch graph (**G**): your local
  branches with work not in `main` yet, newest first, with `↑3` for
  how many commits. Click one to see its work.
- A **Merged branches** switch in the branch graph. Names of branches
  already merged into `main` are hidden until you turn it on. The
  branch you are on always shows.
- **Diff**, a fourth view next to Flow, Folders and Roles. Each card
  shows the file's changed lines, and lines run from the row that uses
  a name to the row that defines it. **Whole file** on a card shows all
  of that file. **B** steps through all four views, and **Shift+B**
  steps back. In the browser and the desktop app.
- Logs, for when something goes wrong. The background server and the
  desktop app write their errors to `server.log` and `desktop.log`,
  and keep the log from the run before. **Open logs** in the desktop
  app's ☰ menu shows both, newest line first, and `kopling logs` shows
  where the files are. Set `KOPLING_LOG=debug` for more detail. Logs
  stay on your computer.

### Changed

- Branch names in the branch graph take the color of their line, so
  you can tell which line is which branch.
- A branch and the remote branch it tracks show as one name, like
  `main · origin`, when they point at the same commit.
- Folder and role names in the desktop app zoom with their box, like
  the cards. Zoomed out, they get smaller instead of turning into
  labels on top that cover the files.

## v0.26.0

### Added

- Search commits in the "Pick changes" drawer, in the browser and the
  desktop app. It looks through the whole history, by words in the
  message, the author, the start of the hash, or a branch name. Press
  `/` to start typing.
- Move through the commit list with the arrow keys, Page Up and Down,
  and Home and End, and press Enter to pick a commit.

### Changed

- Cards in the desktop app look the same at every zoom. Zoomed out,
  they keep all their text, only smaller, instead of showing just the
  name or nothing.

### Fixed

- In the desktop app, a card's colored stripe now curves with the
  card's corners when you zoom in close.

## v0.25.0

### Added

- Select and copy text in the desktop app: code, comments, the summary
  and notes. Drag to select, double-click for a word, and Ctrl+C (⌘C on
  a Mac) to copy. Code copies without line numbers, as in the browser.
- Close a tab in the desktop app with a click of the mouse wheel, as in
  a browser.

### Changed

- Parts are now groups of files that link to each other more than to
  the rest, not threads from a top file. Each file is in one part, and
  a big change has fewer, bigger parts. The browser and the app split a
  change the same way. A picked part shows only its own files, with no
  faded files from other parts.
- Big changes open faster in the browser: the reading order of 2,000
  files takes milliseconds, not most of a second.
- On big changes, the parts bar keeps to one row. **+N more** lists
  every part, and finds one by name or file. Parts with the same name
  show enough of their path to tell them apart.

### Fixed

- On a Mac, a mouse wheel with smooth scrolling zooms the canvas, as
  on Linux, instead of moving it. A trackpad still moves it.

## v0.24.0

### Added

- **A desktop app**, for Linux and Apple Silicon Macs. It shows the
  same canvas as the browser, in a window of its own, and does
  everything the browser page does. Start it with `kopling app`, or
  `kopling app ~/code/web` to open a repo. On Linux it is also in your
  app launcher.
- While the app runs, `kopling` opens repos in it instead of the
  browser. Add `--browser` to open the browser once, or turn off **Open
  in the desktop app** in Settings.
- The app has tabs, like a browser. **Ctrl+T** opens a new tab with the
  start page, **Ctrl+W** closes one, and **Ctrl+Tab** moves between
  them. The mouse's back and forward buttons go to the file you saw
  before or after.
- The app updates itself together with `kopling`.

The app is new. On the Mac it hasn't been tried on a real machine yet:
if it doesn't start, use the browser, and please tell us.

## v0.23.0

### Changed

- Files you mark as reviewed are kept by kopling, not by the browser.
  They now stay when you switch browsers, use a private window, or clear
  the browser's data. Marks you made before move over the first time
  you open the repo.

### Fixed

- Committing a staged rename from the git menu no longer fails.

### Added

- Groundwork for a desktop app: Settings has **Open in the desktop
  app**, and `kopling` takes `--browser`. They do nothing yet, because
  the app isn't released.

## v0.22.0

### Added

- When you step through commits, click **Only this commit** to see just
  the changes made in that commit. Click it again to see everything up
  to it, as before.
- The summary's **Flagged** list is a checklist. Click a flag to tick
  it once you checked it. The heading counts them, like **2 of 5 checked**.
- With several repos, **Write one summary of all repos…** in the
  Summary panel sends one request for the whole change. Each repo gets
  the summary, with only its own flags.
- Remove a summary from the Summary panel: click **Remove…** next to
  who wrote it. It asks once first.
- While a model writes a summary, the panel shows a moving bar and how
  long it has taken. It keeps going if you close the panel.
- The same bar and clock show while the model answers a comment
  thread, and while a repo clones.
- A slim bar runs along the top of the canvas while the changes load.

### Changed

- The summary buttons sit at the top of the Summary panel. With
  several repos, each repo's **Write…** sits beside its name.
- Files are reviewed thread by thread. Each thread starts at its top
  file, then steps back through what it uses, left to right, as Flow
  places them. Card numbers, **N** and **P**, and the next file after
  **Reviewed** all follow this order. Before, files came after the
  files they use.
- Hunks with new logic, and moved hunks, no longer get a tag in the
  diff. New logic is the default, and a move already says where it
  went. Formatting, Renamed and Deleted keep their tags.

## v0.21.0

### Added

- Flow: a view with no folder or role boxes. Cards sit left to right
  along their dependencies. Click **Flow** in the top bar, or press
  **B** to step through Flow, Folders and Roles.
- A function whose signature changed says so in the file panel, with
  how many call sites it has and how many the diff updated. A call over
  several lines, like a JSX tag, counts as updated when the diff
  changes any line in it. Comments don't count as part of a signature.
- A Rust struct or enum, or a TypeScript interface or class, whose
  fields changed shows a table in the file panel: each field added,
  removed, or changed, with its old and new type.
- In an opened card, a line joins two changed functions when one calls
  the other in the same file.
- Each hunk in the diff has a tag: New logic, Formatting, Moved,
  Renamed or Deleted. Hunks that aren't new logic fade, so new code
  stands out.
- Moved code shows as a move, not a delete and an add. It says where it
  went or came from, with a link to jump there.
- In Flow, three or more files with only the same edit, like the same
  rename, show as one card. Click it to see the files.

### Changed

- The canvas opens in Flow. If you picked Folders or Roles before, it
  keeps your pick.

### Removed

- The file panel no longer has a **What to check** or **Worth a look**
  section, and cards no longer get the yellow **!** mark. The agent's
  summary and its flags say what to check.
- `sensitive` in `roles.toml` does nothing now. A file that still has it
  loads as before.

## v0.20.0

### Added

- Change the keyboard shortcuts: in Settings, under Keyboard
  shortcuts, or `keys` in settings.json. Tooltips and the menu show
  your keys.
- Send Anthropic requests through your own gateway: set the address in
  Settings, under Model, or `base_url` in settings.json.
- Headers a gateway needs can go in `ANTHROPIC_CUSTOM_HEADERS`.
- Code in backticks shows as code in comments, why a file is flagged,
  commit messages and pull request titles. Code blocks in ` ``` `
  show as blocks in comments.

### Changed

- Code in summaries stands out more, with a border and a monospace
  font in code blocks.
- On macOS, settings, themes, roles and your own instructions live in
  `~/.config/kopling`, like on Linux. Kopling moves them there from
  `~/Library/Application Support/kopling` the first time it starts.

### Fixed

- Open in editor in Settings works. It said the file must be inside
  the repo.
- A gateway no longer gets the Claude login header with its own token.
  When it turns down kopling's extras, kopling asks again without them.

## v0.18.0

### Changed

- kopling lays out the canvas itself, not the page. The page is
  smaller, and lines take clearer paths around the cards.
- Folders with no links between them sit side by side or stacked, not
  in one long column, so a change across many folders fits the window
  better.
- Columns of cards sit closer together.
- Folders side by side line up along their tops.
- Lines only run together when they end at the same file, so each line
  can be followed to where it goes.
- Two files that use each other get one line, with an arrow at each
  end.

### Fixed

- In Rust code, a file no longer links to a crate its own crate doesn't
  depend on, just because the two share a name.

## v0.17.1

### Fixed

- Nothing changes in the app. A library kopling is built with had a
  security issue in how it is built, and is updated.

## v0.17.0

### Added

- More built-in file roles: `certificate`, `mapper`, `event`,
  `validator`, `error`, `auth`, `ci`, `infra`, `lockfile`,
  `generated`, `i18n` and `asset`.
- `certificate`, `auth`, `ci` and `infra` files are sensitive. **What
  to check** says what to look for in each.
- The `database` role knows Flyway, Liquibase and Alembic migrations.
- The agent's summary. The agent that made a change writes it with
  `kopling summary`, and **Summary** in the top bar, or **S**, shows
  it. Links in it open the file at that line.
- The summary can flag files to check, with why. A flagged card shows
  a small flag, filled for **Must check**, and its file panel shows
  **The summary says**.
- The Summary panel lists the changed files the summary never names,
  and says when the changes moved on since it was written.
- `kopling mcp`, an MCP server for agents. Its tools write the summary
  and read and answer comments, like `kopling summary` and `kopling
  comments`.
- `kopling summarize` and **Write a summary…** ask a model to write the
  summary: the Anthropic API, any OpenAI-compatible API like Ollama or
  LM Studio, or any command, like `claude -p`. Pick it with `model` in
  `settings.json`. The canvas lists the files first, and sends nothing
  until you click **Send**.
- GitHub Copilot can write the summary too. Log in with `kopling copilot
  login`, and see the models your plan allows with `kopling copilot
  models`.
- The Copilot login renews itself when GitHub's token runs out. When it
  can't, **Write a summary…**, **Ask the model** and Settings say so,
  with **Log in again**. Not logged in at all, **Write a summary…**
  offers **Log in…**. Both open Settings at Model.
- **Model** in Settings sets up the model that writes
  summaries and answers comments. Pick the model from the list the
  provider offers. It logs in to Copilot, says whether a key is set,
  and can test the model before you save.
- **Ask the model** on a line comment's thread has that model answer
  it, with the thread, the lines around it and the file's diff. Its
  answer shows as a reply.
- **What was sent**, on a summary or answer a model wrote, shows
  everything kopling sent to the model, as it was sent.
- **Settings…** in the menu: one dialog with a section for each
  setting, which writes the same files you can edit by hand. It sets
  the port, the idle time, updates, language servers, the editor, the
  theme, the model, your prompts, `roles.toml` and the clone folder.
  Each says its default, and **Reset to default** takes it out of the
  file. A file changed by hand shows in it at once. **?** opens it at
  **Keyboard shortcuts**, and it also has **Canvas** (Dependency
  flow), **What's new** and **Tutorial**.
- Your own instructions for the model, in `prompts/summary.md` and
  `prompts/comment.md` in the config folder. `kopling prompt` shows,
  edits, sets and resets them.
- Ctrl+click (⌘+click on a Mac) a name in the diff to go to its
  definition. Holding the key underlines the names it can follow. When
  the diff doesn't show the definition, the whole file opens at it.

### Changed

- Once uncommitted changes are committed, their summary, comments and
  **History** leave the canvas, so the next round starts clean.
  `kopling comments` still lists the comments for the agent.
- The **☰** menu is shorter: **Editor**, **Theme**, **Model**,
  **Dependency flow**, **Keyboard shortcuts**, **What's new**,
  **Tutorial** and **Connect to GitHub** moved into **Settings…**. The
  GitHub login is under **GitHub** there.
- Names under **Imports** and **Exports**, and callers that may break,
  open the file in its own code with the lines flashed, not in a box at
  the top. Lines outside the diff open in the whole file. **← Back** is
  in the panel header now.
- CI files like `.github/workflows/` have the `ci` role, not `config`.
  Terraform files have the `infra` role.

### Fixed

- Lines between cards no longer vanish when the canvas lays itself out
  again, like when several repos load. Before, they could stay gone
  until a card changed size.

## v0.16.0

### Added

- **Shift N** and **Shift P** step to the next and previous commit,
  like **]** and **[**.

### Changed

- The open file's card has a bolder ring with a faint halo. It stays the same
  size on screen when you zoom out, so it is easy to spot.

## v0.15.0

### Added

- A guided tour of kopling, on a demo project. It offers itself the
  first time you open kopling, and **Tutorial** in the **☰** menu runs
  it again. Each step points at one part of the page: press **Enter**
  or click **Next** to go on, **Esc** to stop. Part 2 shows how API
  calls link code across repos.

### Changed

- API links use API terms. In the file panel, **Calls** is now
  **Consumes** and **Called by** is now **Provides**. A controller
  outside the diff shows as **Outside the diff · provides**.
- With several repos, a file panel entry in another repo shows that
  repo's name, in its color, like its chip in the top bar.

### Removed

- No more builds for Intel Macs. v0.14.0 is their last release.
  `kopling update` says so there, and the daily check stops looking.
  Build from source to get newer versions.

## v0.14.0

### Added

- Line comments on any changes, not only pull requests. Point at a line,
  click **+**, and click **Comment**. Threads take answers, and
  **Resolve** folds them away. You can edit or delete your own.
- `kopling comments` prints the comments for an agent or a script, with
  the code around each one. It prints new ones only, then marks them
  read. Flags like `--all`, `--unresolved`, `-r`, `--path` and `--since`
  find older ones. `kopling comments reply` and `resolve` answer them,
  and the answers show on the canvas. `kopling comments wait` waits for
  a review to come in. See "Comments" in the README.
- **Comments** in the top bar, or **C**, lists every thread, open ones
  first, with a pull request's comments on GitHub too.
- A pull request's threads resolved on GitHub fold to one line.

### Changed

- On a pull request, **Post on GitHub** posts a line comment on GitHub.
  **Comment** now keeps it in kopling, for `kopling comments`.

## v0.13.0

### Changed

- difforama is now called **kopling**. Run `kopling` instead of
  `difforama`.
- It now lives at `Stjerna/kopling`. The old install can't update
  itself to the new name, so install it once more:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/Stjerna/kopling/main/install.sh | sh
  ```

  Then remove the old binary: `rm ~/.local/bin/difforama`.
- Settings, themes and language servers now live in `kopling` folders.
  To keep yours, rename the `difforama` folders in `~/.config`,
  `~/.local/state` and `~/.local/share` to `kopling`. On macOS, rename
  `~/Library/Application Support/difforama`.
- A repo's roles file is now `.kopling/roles.toml`. Rename the
  `.difforama` folder to keep it.
- Environment variables now start with `KOPLING_`, like
  `KOPLING_NO_UPDATE`.
- What the page remembers in your browser starts fresh once: files
  marked reviewed, filters, grouping, panel widths and live history.
- The background server now keeps running until `kopling stop`. It no
  longer stops 10 minutes after the last tab closes. To get that back,
  run `kopling idle-timeout 10`.

### Added

- New settings in `settings.json`: `lsp` and `lsp_timeout` set the
  language server options for every run, and `"auto_update": false`
  turns off updates. See "Settings" in the README.
- How the page looks is now saved in `settings.json` instead of your
  browser: live mode, grouping, **Lock boxes**, **Dependency flow**,
  the filter panel, remote branches and panel widths. It no longer
  resets when the server gets another port. Your current picks move
  over the first time you open the page.
- A mistake in `settings.json` no longer resets every setting. Only the
  setting with the mistake takes its default, and each run warns about
  it. Saving from the page keeps it, so you can fix it.
- `kopling idle-timeout` shows or sets how long the background server
  runs with no tab open. `kopling idle-timeout 30` stops it 30 minutes
  after the last tab closes, and `off` keeps it running. A running
  server picks up the change right away.
- `kopling status` shows the idle timeout.
- A big change is now split into threads, in a bar under the top bar.
  Each thread follows a top file down through the code it uses, so you
  can review one thread at a time. Click one, or press **1** to **9**,
  and the canvas shows just that thread, with the shared code it uses
  faded beside it. Each shows how much of it you have reviewed. See "Parts" in the
  README.

## v0.12.0

### Changed

- canvas-review is now called **difforama**. Run `difforama` instead of
  `canvas-review`.
- It now lives at `Stjerna/difforama`. The old install can't update
  itself to the new name, so install it once more:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/Stjerna/difforama/main/install.sh | sh
  ```

  Then remove the old binary: `rm ~/.local/bin/canvas-review`.
- Settings, themes and language servers now live in `difforama` folders.
  To keep yours, rename the `canvas-review` folders in `~/.config`,
  `~/.local/state` and `~/.local/share` to `difforama`. On macOS, rename
  `~/Library/Application Support/canvas-review`.
- A repo's roles file is now `.difforama/roles.toml`. Rename the
  `.canvas-review` folder to keep it.
- Environment variables now start with `DIFFORAMA_`, like
  `DIFFORAMA_NO_UPDATE`.

## v0.11.0

### Changed

- **Dependency flow** is now off by default. Turn it on in the menu.

- Arrows and **Dependency flow** dots now point the other way: from a
  file to the code it uses, like an import. They run left to right, the
  way the canvas reads.

- `kopling` now opens the tab and exits. A server in the background
  keeps the canvas running, and the next run reuses it, so language
  servers don't index the project again.

### Added

- With several repos on the canvas, code that calls an API links straight
  to the controller that serves it in another repo: frontend → BFF →
  core. They link when both fit the same operation in an OpenAPI file in
  one of the repos. A controller the diff didn't touch shows as an
  **Outside the diff · serves** card.
- An OpenAPI file in the diff shows the operations and schemas it changed.
- Open the canvas at plain `http://localhost:4747`. The link no longer
  needs a secret token. The server still only answers its own page, and
  only your user on the computer.
- The server keeps the same port, 4747, between runs. Set `port` in
  `settings.json` to change it, or pass `--port`.
- The background server stops 10 minutes after the last tab closes. Set
  `idle_minutes` in `settings.json` to change that, or to 0 to keep it
  running.
- `kopling status` shows the background server and what it has
  open. `kopling stop` stops it.
- After an update, the next run restarts the background server on the new
  version. Open tabs reload by themselves.
- `--foreground` runs the server in the terminal until Ctrl+C, as before.
- `kopling update` checks for a new release right away, and
  installs it. Use it when the daily update didn't run or failed.

### Removed

- Windows support. There are no Windows builds any more, and Windows
  installs stop getting updates. kopling runs on Linux and macOS.

### Fixed

- Backspace and Delete no longer remove a selected card from the canvas.

## v0.10.1

### Added

- Line comments in the whole file view. Lines from the diff get the
  **+** button and their comment threads, as in the diff view. Other
  lines get none, since GitHub takes no line comments there.

### Changed

- Repos you cloned yourself are found in your home folder, so their pull
  requests in the **Open a repo** dialog and on the home screen open
  your copy. Before, a copy was only found once opened in kopling,
  or when it sat right inside the clone folder. The search reads folder
  names only and skips hidden folders, `node_modules` and the like. On
  macOS it skips Desktop, Documents and Downloads, so macOS doesn't ask
  for access.

## v0.10.0

### Added

- **See who approved.** Pull requests in the **Open a repo** dialog, on
  the home screen and in the **Pull requests** tab show their reviews: a
  green **✓** with how many approved, and a red **✗** with how many asked
  for changes. Hover to see who. Approvals of older commits are faded,
  since new commits were pushed after them.
- The **Review #12** button in the top bar shows the same marks, and
  says **new commits**, **merged** or **closed** when that applies. It
  checks GitHub every two minutes.
- SQL support (`.sql`): colors, definitions and dependencies. Tables,
  views, functions, types and sequences connect to the queries that
  reference them. Column names don't, since names like `id` are in every
  table. postgres-lsp, if installed, checks the dependencies.
- Line comments on pull requests. Point at a line in the diff and click
  **+**. **Comment** posts it on GitHub at once, on that line.
- The line comments already on a pull request show under their lines,
  with their emoji reactions. Click an emoji to add yours or take it
  back. **Reply** answers a thread. With **Live** on, new comments and
  reactions show up by themselves.
- Language servers installed by Neovim's Mason are found too, even when
  they are not on your `PATH`.
- **Install language servers from kopling.** Click the dependency
  pill. A missing server has an **Install** button. It shows what it will
  download, asks, then checks the dependencies again once it is in place. From
  the terminal, `kopling lsp install python` does the same.
  It works for Rust, C and C++, Lua, Zig, Terraform, Python, TypeScript
  and JavaScript, PHP and Bash. Each version is pinned and checked.
- `kopling lsp list` shows each language's server, and where it was
  found.
- `kopling lsp update` updates the servers kopling installed,
  when a new release pins a newer version. The dependency pill shows an
  **Update** button for them too. `kopling lsp remove python`
  removes one.

### Changed

- **Why it needs attention** is now **What to check**, and is more
  specific. A function whose signature changed lists the call sites that
  didn't change with it, and each one opens where it references the
  name. When every call site changed too, it says so.
- Sensitive files say what to check, like "Check who gains or loses
  access" for a policy file.
- New dead code, that nothing references, is a reason to look.
- Reasons are listed strongest first. **No paired test changed** only
  shows with another reason.
- On files without the mark, the section is called **Worth a look**.
- The mark on files that need attention is quieter: a small yellow **!**
  dot next to the `+` and `−` counts, instead of a **⚠** sign and a
  heavy border.
- In the file panel, **Uses** and **Used by** are now **Imports** and
  **Exports**, without the grey hint text. **Where it is used** is now
  **References**.
- The **Used by** filter is now **Exported to**, and **Unused code** is
  now **Dead code**.
- Links are now called **dependencies**, in the top bar, the filters and
  the menu (**Dependency flow**). **Focus** steps are now **hops**.
- Name matches that no language server checked are called
  **Unresolved**.
- The **Open a repo** dialog now finds your local copy of a repo whose
  remote uses an SSH host alias from `~/.ssh/config`, like
  `git@github-work:org/repo.git`. Before, it asked you to clone it again.
- With several repos picked, **Open in new tab** is now **Open together
  in new tab**. It opens them on one canvas in one new tab. Before, it
  opened a tab for each, and browsers blocked all but the first.

## v0.9.0

### Added

- **Needs attention.** The file panel says why a file's changes are riskier
  than the others: a changed signature whose callers may break, how many
  files use the changed code, a sensitive kind of file like a migration,
  or no test changed with it.
- The few files with the most reasons get a dark border and a yellow
  **⚠** warning sign on their card. Hover the sign to see why.
- Changed symbols now say when their signature changed.
- Roles can be marked `sensitive = true` in `roles.toml`. Database,
  schema, config, middleware and policy files are sensitive by default.
- **Flowing links.** Small dots flow along each link, from the file
  that defines the code to the file that uses it. Turn them off in the
  menu. They stay off if your system asks for less motion.
- **Pull requests update themselves.** With **Live** on, new commits
  pushed to an open pull request show on the canvas within a minute.
- **Your pull requests and repos.** The **Open a repo** dialog now shows
  your pull requests and GitHub repos, next to the repos on this
  computer. Pull requests come in two groups: waiting for your review,
  and opened by you. Outside a repo, the start page shows the same.
- **Clone to open.** Open a repo or pull request that isn't on this
  computer yet. Pick a folder, and it is cloned first.
- **YAML and Markdown** files now get colors. Code blocks in Markdown
  are colored in their own language.

### Changed

- The branch icon at the top left is gone. Click the range next to the
  repo name, or press **G**, to pick other changes. The orange dot for
  uncommitted changes now sits after the range.
- The **+ Add repo** button now only shows with several repos on the
  canvas. With one repo, click the repo name or press **O** to open or
  add a repo.
- Link arrows now point at the file that uses the code, the way it
  flows.
- **Find**, **Filters** and the box lock moved from the top bar into the
  menu (☰). The keys **/** and **F** still work.
- **Nested folders.** Folder boxes now sit inside each other, from the
  repo root down. Each box shows only its own name, like `canvas/`
  inside `ui/src/`. Links still run left to right, across the boxes.
- Tests now sit in their own folder box, close to the code they test.
- The **Live** button now also shows with a pull request open.

## v0.8.0

### Added

- **Review pull requests.** With a pull request open, click
  **Review #12** in the top bar. Approve it, request changes, or just
  comment. It uses your `gh` login.
- A comment is optional when you approve, and needed otherwise.
- The review covers the commits you looked at. If new commits were
  pushed since you opened it, you are told before you send.
- On your own pull request, you can only comment, as on GitHub.
- The review dialog says which repo, pull request and branches you are
  reviewing.
- Press **R** with no file open to review the pull request. With a file
  open, **R** still marks that file reviewed.
- With pull requests open in several repos, **Review** and **R** list
  them all, so you pick which one to review.
- **Connect to GitHub.** The first time you open kopling, it asks
  you to log in. It works with GitHub.com and GitHub Enterprise.
- Copy the code it shows, and enter it on the GitHub page it links to.
- Said no, or logged out? Use **Connect to GitHub** in the menu.
- **Lock the boxes.** Boxes on the canvas are locked in place by default.
  Click the lock in the top bar to move them, and again to lock them.

### Changed

- The **Pull requests** tab only shows for repos on a host you are
  logged in to.
- The **Live** button only shows when you look at uncommitted changes.

## v0.7.2

### Changed

- Every release now runs the full test suite first, and is only
  published if all tests pass.
- **What's new** now also lists themes and the JetBrains change under
  v0.7.0. They shipped then, but were missing from the list.

## v0.7.1

### Changed

- When you mark a file reviewed, with **R** or the **Reviewed** tick,
  the next unreviewed file opens.
- In the branch graph, clicking a commit shows it but keeps the graph
  open. Shift-click another commit to pick everything between.

### Fixed

- Shift-clicking in the branch graph no longer highlights the text.

## v0.7.0

### Added

- **File roles.** Each file card says what part the file plays, like
  `test`, `controller`, `service` or `config`.
- Tests sit next to the code they test, in that code's folder box. The
  card says which file it tests, and where the test really lives.
- Group the boxes by role instead of by folder: click **Roles** in the
  top bar, or press **B**. Each role gets a box, like
  **Controllers 3** or **Tests 5**, and the cards glide into them. Each
  card then shows its folder. **Folders** goes back. A strip under the
  top bar counts the roles; click one to see only those files.
- Set your own roles in `.kopling/roles.toml` in a repo, or in
  `roles.toml` in your config folder for every repo. One role can match
  many names, like both `*Controller.*` and `*Resource.*`.
- `kopling roles check`, `roles explain` and `roles defaults` help
  you, or an agent, set up roles. `kopling roles --help` explains
  the format.
- Built-in roles: test, database, docs, style, schema, config, script,
  entry point, controller, route, middleware, policy, service, job,
  client, repository, store, serializer, model, view, component, page,
  hook, helper and type.
- A **Role** filter in the filter panel.
- `--print` shows each file's role, and a count per role.
- **Themes.** Pick **Theme** in the menu: Match the system, Light, Dark,
  Solarized Light, Nord, Gruvbox Dark, or Kanagawa Wave, Dragon or Lotus.
  Change any color with a picker or a CSS color. Each theme keeps its
  own changed colors.
- Save the current colors as a theme file, or write your own `.json`
  theme in `kopling/themes` in your config folder.

### Changed

- Names defined in tests no longer make links. What counts as a test now
  comes from the `test` role, so your own roles rules decide it. The
  built-in rules also count fixtures, mocks and stories as tests.
- JetBrains IDEs open the file inside the repo's project, not on its
  own. Your own editor command can use `{root}` for the repo folder.

## v0.6.0

### Added

- After an update, a **What's new** popup shows what changed since the
  version you used last. It shows once, and not on a fresh install. Open
  it again from the menu.

### Changed

- Pick a range of commits in one go: in the branch graph, shift-click
  one commit, then shift-click another. The graph stays open after the
  first click and marks where the range starts. **Esc** clears the mark.

### Fixed

- Updated `rustls-webpki` to fix a security issue (RUSTSEC-2026-0382).

## v0.5.0

### Added

- The branch graph links to the repo's page on the web, like
  `github.com/owner/repo`.
- A **Pull requests** tab in the branch graph lists the open pull
  requests on GitHub. Type to filter them. Click one to see its changes:
  from where it split off its base to its last commit. Pull requests from
  forks work too. It needs the GitHub CLI (`gh`), logged in.
- Find a file on the canvas: press **/** or click **Find**, then type
  part of its name. The letters only need to be in order, so `rpk` finds
  `RepoPicker.tsx`. **Enter** opens the file.
- The repo picker has a search box. Type to find a repo by name in
  Recent and in the folder shown. **Enter** opens it.
- HCL support, including Terraform and OpenTofu (`.tf`, `.tfvars`,
  `.tofu`, `.hcl`): colors, definitions and links. Blocks like
  `variable "region"` link to their uses, like `var.region`. terraform-ls
  or tofu-ls, if installed, checks the links.
- Scroll wide code sideways: **H** or **←** goes left, **L** or **→**
  goes right.
- Move between files: with a file open, **Shift** with **H J K L** or an
  arrow opens the nearest file box that way.
- A **Worktrees** tab in the branch graph lists the repo's worktrees,
  like the ones agents make in `.claude/worktrees/`. An orange dot means
  uncommitted changes. Pick them like repos in the repo picker: open one
  here, open each in a new tab, or add them to the canvas to see them
  side by side. Ctrl+click or Shift+click picks more than one.

### Changed

- Worktrees kept inside a repo, like `.claude/worktrees/`, no longer
  make that repo look like it has uncommitted changes.
- The live history opens with **U** now, not **H**. **H** scrolls the
  code left.
- With several repos open, the review order goes repo by repo: all
  files of the first repo, then all of the next, and so on.
- When you drag a card and let go, its links redraw as straight lines
  with right-angle turns that go around the other cards, like when the
  canvas first opens. Before, they turned into plain curves. Links that a
  moved card now covers redraw too.
- **H**, **J**, **K**, **L** and the arrows scroll the code view
  smoothly instead of jumping.
- Shorter file names in the side panel, so deep paths like in Kotlin or
  Java projects fit. The panel title is just the file name, with its
  folder on its own line below. Lists like **Used by** show only file
  names. When two files share a name, just enough of the folder shows to
  tell them apart. Hover a name to see the full path.
- With no range flag, the canvas opens on uncommitted changes, even when
  there are none yet. Before, a clean repo opened on the branch's work or
  the last commit. Now an agent that starts it sees its edits live, in
  every repo. Repos opened from the browser still get a suggested range.

## v0.4.0

### Added

- Open several repos on one canvas from the terminal: repeat `-r`, as in
  `kopling -u -r ../frontend -r ../core`. A range flag applies to
  every repo.
- `--help` has examples, and says how to run it from a script or an
  agent: it runs until Ctrl+C, so start it in the background. The README
  shows how to ask an agent to open it.
- With live mode on and no uncommitted changes yet, the canvas says it is
  waiting for changes, not that the range is empty.
- A favicon, so the browser tab is easy to spot.
- A **Git** button at the top of the branch graph. It shows how many
  commits there are to pull (↓) and to push (↑).
  - **Fetch**, **Pull** and **Push**. Pull only fast-forwards.
  - **Commit…** commits the files on the canvas. Pick which ones, or
    click **Reviewed only**.
  - **Discard all changes…** throws away every change on the canvas.
- **Discard…** in a file's panel throws away that file's changes. A note
  offers **Undo** until kopling stops.
- With several repos, each repo's drawer has its own **Git** button.
- **Whole file** in a file's panel shows every line of the file, with
  the changes marked in place. **Changes** goes back to the diff. Press
  **W** to switch. Your pick stays as you move between files.
- Scroll a file's panel with **J** and **K**, or the **↓** and **↑** keys.
- Drag the edge of the file panel to change its width, like the filter
  panel and the branch graph.
- Links to code the diff added are green. They show where new shared code
  went, so you can check the right file owns it. Pick a file to see the
  names on its green links, or hover a link.
- A live history panel. Click **History** in the top bar or the live
  note, or press **H**. It lists every live update, newest first, with
  the time and the files it touched. Click a file to open it.
  Reloading the page keeps it, until the tab closes.
- **Open in editor** at the top of a file's panel, or press **E**. It
  opens the file at the first changed line. **Open here** on each block
  of the diff opens it at that block.
- Pick your editor the first time, or later from the **☰** menu. VS Code,
  Cursor, Zed, Sublime Text, JetBrains IDEs, Emacs and more are found by
  themselves. Neovim, Helix and Vim open in a new terminal window.
- **My own command** runs any command, like
  `tmux new-window nvim +{line} {file}`.

### Changed

- The live history opens with **U** now, not **H**. **H** scrolls the
  code left.
- **Remote branches** is on by default in the branch graph. If you
  turned it off, it stays off.
- With many repos on one canvas, the branch graph opens again. Before,
  it stayed hidden once the repo chips no longer fit the top bar.
- The seventh repo and on reuse the repo colors, so every repo has one.

## v0.3.0

### Added

- A filter panel on the right. Open it with **Filters** in the top bar, or
  press **F**.
  - Fade or hide the files the filters leave out.
  - Focus on the open file: show only files 1, 2 or 3 links from it.
  - Leave out reviewed files, and files where only comments or blank
    lines changed.
  - Show only files whose changed code 1, 3 or 10 or more files use.
  - Show only files with changed code nothing uses, found by language
    servers.
  - Fade or hide links by type: **Calls**, or **Other uses** (types,
    imports and values).
  - Filter by status, symbol change, symbol kind, language and folder.
    **Only** keeps just one.
- The live note says how many updated files are filtered out.
- `--json` output: each link use has `called`, and each changed symbol
  has `unused`.
- Drag the edge of the filter panel or the branch graph to change its
  width. Arrow keys work too, and double-click resets it. The width is
  kept in your browser.

### Changed

- The live history opens with **U** now, not **H**. **H** scrolls the
  code left.
- **Functions**, **Outside users** and **Generated** moved from the top
  bar into the filter panel.
- **N**, **P** and the next-file button skip filtered-out files.
- Links to names the diff didn't touch are faint until you click one of
  their files.
- More room between cards, and links go around the cards they pass
  instead of under them. A card you drag gets plain curved links again.
- Arrowheads take their link's color.

### Removed

- The **Any two refs** box in the branch graph. Shift-click two commits
  instead, or use `--from` and `--to` on the command line.

## v0.2.2

### Added

- Pick several repos at once in the repo picker. Click picks one repo,
  Ctrl+click (Cmd+click on macOS) adds or drops one, and Shift+click picks
  every repo from your last click to this one.
- Open the picked repos together on one canvas, each in a new tab, or add
  them to the canvas open now. If the browser blocks some tabs, the
  picker says so and stays open.
- Cards glide to their new place when the layout changes. New cards fade
  in, removed ones fade out. Skipped when your system asks for reduced
  motion.

### Changed

- The live history opens with **U** now, not **H**. **H** scrolls the
  code left.
- The Recent list in the repo picker shows the last 5 repos, not 12.
- The top bar is calmer with several repos. Repo chips shorten their
  ranges, then scroll. The links count and language-server status share
  one pill.

### Removed

- The **Play** button in the commit step bar. Step with the arrows, the
  dots, or the **[** and **]** keys.

### Fixed

- A git worktree kept inside the checkout, like `.claude/worktrees/`, no
  longer breaks the canvas.
