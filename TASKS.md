# Task Breakdown

Working plan for `cosmic-time-tracker`, a COSMIC panel applet. See `idea.md` for
the original concept. This file is the up-to-date reference — update it as
decisions change instead of re-deriving them from chat history.

## Picking back up — as of 2026-08-05

Phases 0-5 are committed (see git log) and **all user-confirmed working
live**, including Phase 3's "second window doesn't render in an applet"
bug and its fix (see "Known bug, fixed" below) and Phase 5's session log
(the user said "Everything working!" after testing add/edit/delete/
filter/backfill in the real panel, with screenshots). Phase 4
(task-management add/edit/archive) was accepted with "Good job!" but
without an explicit statement of live re-testing — treat it as *probably*
fine, just not to the same confirmed-by-screenshot standard as 3 and 5,
if something in its neighborhood ever misbehaves.

A visual-polish pass followed, driven by the user's screenshots of all
three popup views (see "Visual polish pass" below) — not yet committed
or re-verified live as of this note.

### Visual polish pass (post Phase 5, pre-commit)

From screenshots: every button was `widget::button::text` (bare colored
label, no chrome), the 5-button period picker wrapped "All time" onto a
second line mid-word, and same-view content ran together with no visual
separation between tasks/sessions or before nav buttons like "More"/
"Back". Fixed:

- Buttons now use real button classes:
  `suggested` (accent-filled) for the primary/positive action in a
  context — Start, Add task, Add session, Save; `destructive` (red) for
  Stop and Delete and *going into* Archive (not Unarchive — reversible,
  so it stays `standard`); `standard` (bordered, neutral) for
  everything else — Edit, History, Back, Cancel, More, Unarchive.
- `Period::short_label`: "All time" → "All" (one word, so 5 periods fit
  without wrapping).
- `period_selector` is now a 3-then-2 button grid (was one 5-button row)
  with the *selected* period shown as a `suggested` button instead of
  `[bracketed]` text — reads as an actual toggle now, not just text.
- `widget::divider::horizontal::default()` between sibling tasks/manager
  rows, and before "More"/"Back" nav buttons, in all three views;
  `::light()` between individual sessions in the history view (a finer
  visual weight since there can be many of them).
- Nothing about the underlying widget *tree structure* changed (no new
  layout primitives risked) — this was a styling-and-separators pass
  only, deliberately conservative given how the Phase 3 `window::open`
  attempt went. `cargo build`/`--release`/`test` clean, 39 tests still
  passing (styling isn't asserted by tests — nothing to update there).
  Reinstalled to `~/.local/bin/cosmic-time-tracker`.
- **Not yet re-verified live.** Next time in the panel: confirm buttons
  now look like buttons (filled/bordered, not bare text), the period
  picker in the manager's add-task form and in each task's edit form
  shows two rows without wrapping, and dividers show up between tasks,
  between sessions, and before More/Back.

### Known bug, fixed: don't open a second top-level window from the applet

Phase 3 originally gave "More" a `Message::OpenTaskManager` handler that
called `iced::window::open(..)` to spawn a genuine second top-level
window for task management (title bar and all), matching the plan's
"task management window" wording literally. **Confirmed broken in the
live panel**: clicking "More" opened a transparent, unresponsive window
with only a title bar — no crash, no panic, no stderr output, it just
didn't render or accept input. Standalone (`cargo run` /
`CTT_AUTO_OPEN_POPUP=1 cargo run`) never reproduced it — the popup itself
was always fine, confirmed by the user (task list rendered correctly;
only "More" broke it). Root cause not fully diagnosed (most likely: an
applet's process/surface setup isn't equipped for a genuine `xdg_toplevel`
window the way a normal `cosmic::app::run` application is — the
`multi-window` example that pattern was copied from is *not* an applet),
but not worth digging further into *why* — the fix is to not do that.

Fixed by keeping task management **inside the same popup** instead: added
a `PopupView { Tasks, TaskManager }` enum field on `AppModel`. "More" sets
`popup_view = TaskManager`, "Back" sets it back to `Tasks`; `view_window`
picks which content to render based on it. No second window, no
`window::open`, no `on_close_requested` branching. If a *real* separate
window ever turns out to be necessary later, treat it as a research spike
on its own (probably: spawn a genuinely separate process/binary, the way
some applets shell out to `cosmic-settings`, rather than a second window
inside the applet's own event loop) — don't just retry `window::open`.

Debug tool added along the way and kept: setting `CTT_AUTO_OPEN_POPUP=1`
when running the binary standalone dispatches `Message::TogglePopup`
immediately on init, so the popup content can be exercised (though not
screenshotted — no automated screenshotting of the user's live session)
without a click. Doesn't affect normal (panel-embedded) operation.

### Phase 3 state

- `app.rs`'s `TaskRow` (per-task: the `db::Task`, `open_since: Option<i64>`
  from `db::open_session_start`, and `period_total_secs` from
  `db::total_for_task` using `db::Period::from_metric_str(&task.main_metric)`)
  is recomputed by `refresh_tasks()` on init, every popup open, and every
  `Message::Tick`.
- Subscription: `cosmic::iced::time::every(1s)` → `Message::Tick`, but only
  while `self.popup.is_some()` — no background tick while the panel's
  closed.
- Each row renders name / big `HH:MM:SS` live timer (or `--:--:--` when
  not tracking) / small "Nh Nm this <period>" line / a Start-or-Stop
  button wired to `Message::ToggleTracking(task_id)` →
  `db::start_tracking`/`db::stop_tracking`.
- "More" / "Back" switch `popup_view` between the task list and a
  placeholder task-management view ("Coming in Phase 4") — see above.
- Verified automatically, then **confirmed working live** by the user
  (task list + "More"/"Back" in-popup switch, no second window).

### Phase 4 state

Built on top of the fixed `PopupView::TaskManager` view:

- `ManagerRow` (in `app.rs`): a task plus its totals across *all five*
  `db::Period::ALL`, not just its own `main_metric` — per the phase spec
  ("view totals per task across all periods"). Computed by
  `refresh_manager_tasks()`, called on `OpenTaskManager` and after every
  add/edit/archive/unarchive.
- Add-task form: `widget::text_input` for the name (`Message::
  NewTaskNameChanged`, submit-on-Enter via `.on_submit`) + a
  `period_selector` (a row of small buttons, one per period, selected one
  bracketed — deliberately *not* `widget::dropdown`; the applet examples
  route dropdowns through `popup_dropdown`/`cosmic::surface::Action` for
  extra popup-in-popup plumbing this project doesn't have yet, and after
  the window::open scare above there was no appetite to gamble on another
  under-verified applet-specific widget path this session) + an "Add
  task" button → `Message::AddTask`, which trims and no-ops on a blank
  name.
- Each task row: name (annotated "(archived)" if archived) / all-periods
  totals line / Edit + Archive-or-Unarchive buttons. `Message::
  StartEditTask` swaps that row for an inline edit form (same text input
  + period selector, plus Save/Cancel); `SaveEdit` no-ops on a blank name
  (edits aren't a delete-by-accident path) but always clears the draft;
  `CancelEdit` discards changes.
- `archive_task`/`create_task`/`edit_task` all got their first callers
  here — the "no tasks yet" tracker-view empty state is now genuinely
  reachable end-to-end (add a task in the manager, it shows up with a
  working Start/Stop button in the task list).
- New tests: an `app::tests::test_app()` helper builds an `AppModel`
  directly (bypassing `cosmic::Application::init`, which needs a real
  applet runtime) with `cosmic::Core::default()` and an in-memory DB, then
  drives `update()` with real messages — add → edit → archive →
  unarchive round-trip, blank-name no-ops (add and edit), cancel-discards,
  and `OpenTaskManager` resetting draft state. 26 unit tests total, all
  passing; `cargo build`/`--release`/`test` clean;
  `timeout 4 ./target/release/cosmic-time-tracker` runs standalone with no
  panic/stderr output. Reinstalled to `~/.local/bin/cosmic-time-tracker`.
- Not explicitly re-verified live by the user (see note above) — if
  add/edit/archive/unarchive ever seem to misbehave in the panel, check
  this phase first before assuming Phase 5 broke it.

### Phase 5 state

Reached from the task manager: each `ManagerRow` got a third button,
"History" → `Message::OpenSessionLog(task_id)`, switching the popup to a
new `PopupView::SessionLog`. "Back" from there returns to the task
manager (`BackToTaskManager`), not the task list.

- `SessionLogState` (in `app.rs`): the task's full unfiltered session
  list (`db::list_sessions_for_task`, refreshed by
  `refresh_session_log()` after every add/edit/delete), a date-range
  filter (`filter_from`/`filter_to`, raw `YYYY-MM-DD` text, applied at
  render time by `filtered_sessions()` — blank/unparseable bounds mean
  "no bound on that end," not "show nothing"), an add-session draft, an
  optional in-place edit draft (`EditingSession`), and a `error:
  Option<String>` shown at the top of the view for the last failed
  add/edit/delete.
- Time fields are plain `YYYY-MM-DD HH:MM` text inputs, parsed/formatted
  in the system's local timezone via `jiff`'s `strptime`/`strftime`
  (`parse_local_datetime`/`format_local_datetime` in `app.rs`) — chosen
  over `Zoned`'s `Display`/`FromStr` round trip (which embeds a full
  offset+IANA-zone suffix) because a human is meant to type these by
  hand. A **blank End field is valid and means "still tracking"**
  (`parse_optional_local_datetime`, mirrors `db::Session.end: Option<i64>`
  everywhere else) — not an error, not "same as now."
  `SESSION_TIME_FORMAT_HINT` is the error text shown for anything else
  unparseable.
- Add a session: `Message::AddSession` → `db::add_manual_session`. Edit a
  session: `Message::StartEditSession` swaps that row for an inline form
  (same field set), `SaveSessionEdit` → `db::edit_session`. **Overlap
  rejection surfaces `err.to_string()` in `state.error` and *deliberately
  leaves the edit draft open*** (doesn't clear `state.editing`) so the
  user can adjust and retry in place — this is the literal "inline edit
  of start/end with overlap-violation error surfaced in UI" line from
  the plan, not a generic error path. `CancelSessionEdit` discards the
  draft. `Message::DeleteSession` → `db::delete_session`.
- `edit_session`/`add_manual_session`/`delete_session`/
  `list_sessions_for_task`/`Session` all got their first callers here.
- Popup content is wrapped in `widget::scrollable` for this view only (a
  task's full history can grow arbitrarily long) — the Tasks/TaskManager
  views weren't touched, to keep this change scoped to new code rather
  than risking the already-confirmed-working views.
- New tests (13): datetime/date helper round-trips and edge cases
  (blank/garbage handling, the "blank End means still tracking"
  three-way outcome, date-range bound arithmetic), plus `test_app()`-
  driven flows for add/edit/delete, blank-end-is-valid,
  bad-format-is-rejected, **overlap-keeps-the-draft-open**, cancel, and
  the date-range filter. 39 unit tests total, all passing;
  `cargo build`/`--release`/`test` clean; standalone binary runs with no
  panic. Reinstalled to `~/.local/bin/cosmic-time-tracker`.
- **Not yet verified live.** Check for real in the panel: History from a
  task, add a session with a real start/end, confirm it shows in the
  list; add one with a blank End and confirm it says "still tracking";
  edit a session to overlap another *same-task* session and confirm the
  error text appears **and the edit form stays open** rather than
  reverting; delete a session; set a date-range filter and confirm
  sessions outside it disappear from the list (but aren't deleted —
  clear the filter and confirm they're back).

Loose end, not urgent: `sudo dnf install wayland-devel libxkbcommon-devel
mesa-libEGL-devel fontconfig-devel freetype-devel expat-devel` so future
builds don't need `scripts/setup-dev-sysroot.sh`'s no-sudo workaround.

Next: **Phase 6 — Settings**. `week_start` (currently the hardcoded
`WEEK_START` const in `app.rs`) moves into the `settings` table, and
`WeekStart::Sunday` finally gets a caller.

### Phase 6 state

`src/db/settings.rs` (new): `get_week_start`/`set_week_start`, a thin
`key = 'week_start'` read/write over the existing `settings` table.
Missing/unrecognized values default to `WeekStart::Monday`
(`WeekStart::from_setting_str`, mirrors `Period::from_metric_str`'s
"wrong-looking default over a crashed popup" precedent). `set_week_start`
is an upsert (`ON CONFLICT(key) DO UPDATE`) so re-saving doesn't hit the
`key` `PRIMARY KEY`.

- The hardcoded `WEEK_START` const in `app.rs` is gone. `AppModel` now
  carries `week_start: db::WeekStart`, loaded once in `init` via
  `db::get_week_start` (falls back to `Monday` if the DB failed to open)
  and used by both `refresh_tasks`/`refresh_manager_tasks` in place of
  the old const.
- New `PopupView::Settings`, reached from a "Settings" button added
  alongside "Back" in the task-manager view's footer (not the Tasks
  view — settings is management, not day-to-day tracking).
  `week_start_selector` is a
  `Period`-selector-style dropdown (`WeekStart::label`/`ALL`-equivalent
  `[Monday, Sunday]` array) — picking a value fires
  `Message::WeekStartSelected`, which persists via `db::set_week_start`,
  updates `self.week_start`, and refreshes both the Tasks and
  task-manager totals immediately (no separate Save button — a
  two-option setting doesn't need a draft/commit step the way task/session
  edits do). "Back" reuses `Message::BackToTasks` rather than adding a
  fourth back-message, since it does exactly what Settings' back button
  needs (return to `PopupView::Tasks`, refresh).
- Timezone: no UI at all, not even an info line — every `jiff` call
  already uses `TimeZone::system()`, and a static "it's your OS's" caption
  in the settings view added a section for a setting that isn't a
  setting. Revisit only if an in-app override is ever actually needed,
  per the plan.
- New tests (4): `WeekStart::from_setting_str`/`to_setting_str` round
  trip (`db/totals.rs`), `get_week_start` default-to-Monday and
  `get_week_start`/`set_week_start` round trip including overwrite
  (`db/settings.rs`), and an `app.rs` `test_app()`-driven flow
  (`OpenSettings` → `WeekStartSelected` → persisted in the DB, survives
  `BackToTasks`). 43 unit tests total, all passing; `cargo build`/
  `--release`/`test` clean. Reinstalled to `~/.local/bin/cosmic-time-tracker`.
- **Not yet verified live.** Check for real in the panel: Settings button
  from the Tasks view, switch Week starts on to Sunday, confirm a task
  whose `main_metric` is Week now totals from Sunday (compare against the
  task-manager's per-period breakdown), quit/relaunch the applet and
  confirm the choice stuck.

Next: **Phase 7 — Polish**.

## Finalized design decisions

- **Storage**: single SQLite DB (`rusqlite`, bundled feature — no system
  libsqlite3 dependency) at `~/.local/share/cosmic-time-tracker/data.db`,
  WAL mode. No more JSON config/data file.
- **Sessions, not counters**: time is stored as `{task_id, start, end}` rows.
  `end IS NULL` means "still tracking." All period totals (day/week/month/
  year/all-time) are *derived* by querying + clipping sessions to the period
  window at read time — no stored running totals, no midnight/Sunday reset
  logic, nothing to get out of sync.
- **Power loss / crash while tracking is a non-issue**: an open session
  (`end IS NULL`) simply persists across reboots. It only closes when the
  user explicitly stops it. No reconciliation logic needed.
- **Simultaneous tracking across tasks is allowed.** Each task's play button
  is independent. Enforced only per-task: a unique partial index prevents a
  single task from having two open sessions at once.
- **Overlap validation**: sessions may NOT overlap other sessions of the
  *same* task (checked at insert/update time, in the same transaction).
  Overlaps across different tasks are fine and expected.
- **Manual editing**: users can view all sessions for a task and fix
  start/end times by hand (e.g. forgot to stop tracking), or add a session
  manually to backfill time. This is a first-class feature, not an escape
  hatch.

### Schema

```sql
CREATE TABLE tasks (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    main_metric  TEXT NOT NULL DEFAULT 'day',  -- day|week|month|year|all_time
    archived     INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL
);

CREATE TABLE sessions (
    id       INTEGER PRIMARY KEY,
    task_id  INTEGER NOT NULL REFERENCES tasks(id),
    start    INTEGER NOT NULL,   -- unix seconds
    end      INTEGER,            -- NULL = still tracking
    note     TEXT
);
CREATE INDEX idx_sessions_task_start ON sessions(task_id, start);

CREATE UNIQUE INDEX idx_one_open_session_per_task
    ON sessions(task_id) WHERE end IS NULL;

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);  -- e.g. week_start = 'monday'
```

Overlap check (same transaction as the write):
```sql
SELECT COUNT(*) FROM sessions
WHERE task_id = ?1 AND id != ?2
  AND start < ?4 AND (end IS NULL OR end > ?3);
-- ?3 = candidate start, ?4 = candidate end
```

### Tech stack

- **UI**: `libcosmic` (git dep on pop-os/libcosmic, built on `iced`) —
  applet button + popup surface via layer-shell. Per-second timer via an
  `iced::time::every` subscription, not a manual thread.
- **DB**: `rusqlite` with `bundled` feature.
- **Time math**: `jiff` (preferred over `chrono` for correct local-time /
  DST-safe period-boundary arithmetic).
- **Serde**: only needed if we still want a tiny settings/manifest file;
  most persistent state now lives in SQLite.

## Phases

### Phase 0 — Project scaffold
- [x] `git init`, `.gitignore`
- [x] `cargo init`, base `Cargo.toml` metadata
- [x] Wire up `libcosmic` git dependency + confirm a minimal applet builds
      and loads in a COSMIC session (blank icon, empty popup)
      - `src/app.rs`: minimal `AppModel` — panel icon
        (`accessories-clock-symbolic`) that toggles an empty popup. No
        i18n/`cosmic_config` yet (settings will live in SQLite, not a
        separate config layer — see below).
      - `resources/app.desktop` + `resources/icon.svg` added so
        `cosmic-panel` can discover it (`X-CosmicApplet=true`).
      - APP_ID: `com.20dash.CosmicAppletTimeTracker`.
      - System `-devel` packages (`wayland-devel`, `libxkbcommon-devel`,
        etc.) weren't installed and sudo wasn't available non-interactively
        in the build session; worked around with a local pkg-config sysroot
        (see `scripts/setup-dev-sysroot.sh`). On a normal machine, just
        `sudo dnf install` the packages listed in `README.md` instead — the
        sysroot script is a no-sudo fallback only, not the default path.
      - `cargo build --release` succeeds (28M binary); binary runs
        standalone without crashing (layer-shell surface inits cleanly).
        Not yet added to the live panel via COSMIC Settings — that's a
        manual step (see README).
      - No version tag/branch of `libcosmic` matches the installed
        `cosmic-panel` 1.3.0 release — depending on `master` is what the
        whole ecosystem does (confirmed no stable branch exists either).
        If panel embedding misbehaves later, version drift is the first
        thing to suspect.

### Phase 1 — Data layer
- [x] `db` module: open/create DB at XDG data dir, run schema migration(s)
      (`src/db/mod.rs` — `open()` for the real XDG-path DB with WAL mode,
      `open_in_memory()` for tests)
- [x] `create_task`, `list_tasks`, `edit_task`, `archive_task`
      (`src/db/tasks.rs`)
- [x] `start_tracking(task_id)`, `stop_tracking(task_id)` (unique-index
      enforced, one open session per task) (`src/db/sessions.rs`)
- [x] `edit_session`, `delete_session`, `add_manual_session` — all routed
      through the overlap-check-in-transaction path (`src/db/sessions.rs`)
- [x] Totals: period-boundary calculation (respecting `week_start` setting
      and local timezone via `jiff`) + clip-and-sum query for day/week/
      month/year/all-time (`src/db/totals.rs`)
- [x] Unit tests: boundary clipping across a period edge (midnight-spanning
      session), overlap rejection (same-task rejected, cross-task and
      self-edit allowed), open-session-clipped-to-now totals — 16 tests,
      `cargo test --bin cosmic-time-tracker`
- Not done here, deferred to Phase 6: `week_start` is a `WeekStart` enum
  parameter today, not yet read from the `settings` table (table exists in
  the schema, unused so far).

### Phase 2 — Applet shell
- [x] Panel icon (clock), click opens popup (done in Phase 0)
- [x] `.desktop` file + applet manifest so `cosmic-panel` can load it
      (done in Phase 0)
- [x] Popup skeleton wired to the `db` module — `AppModel` opens the DB in
      `init`, caches `list_tasks` results, refreshes on popup open, and
      renders task names (or an empty/error fallback) in `view_window`
      (`src/app.rs`)

### Phase 3 — Main panel UX
- [x] Task row: name, big live timer (subscription-driven, 1s tick) when
      tracking, small "N this <mainMetric>" total, play/pause button
      (`src/app.rs` — `TaskRow`, `view_row`, `Message::Tick`/
      `ToggleTracking`)
- [x] "More" button → switches the popup to a task-management view
      (`PopupView` enum on `AppModel`; content is a Phase 4 placeholder).
      **Not** a second top-level window — that was tried first via
      `iced::window::open` and confirmed broken live (transparent,
      unresponsive, no error). See "Known bug, fixed" above.

### Phase 4 — Task management view
- [x] Add / remove(archive) / edit tasks (name, main_metric) — "remove" is
      archive/unarchive, not delete; there's no task-delete anywhere in
      the plan, archiving is the only removal path (`src/app.rs` —
      `AddTask`/`StartEditTask`/`SaveEdit`/`CancelEdit`/`ArchiveTask`/
      `UnarchiveTask`)
- [x] View totals per task across all periods (`ManagerRow.totals`, all
      of `db::Period::ALL`)

### Phase 5 — Session log / manual editing
- [x] List sessions for a task, filterable by date range
      (`PopupView::SessionLog`, `filtered_sessions()`)
- [x] Inline edit of start/end with overlap-violation error surfaced in UI
      (`StartEditSession`/`SaveSessionEdit` — error keeps the draft open,
      see "Phase 5 state")
- [x] Delete session (`Message::DeleteSession`)
- [x] Add manual session (backfill) (`Message::AddSession`; blank End =
      still tracking)

### Phase 6 — Settings
- [x] `week_start` (Mon/Sun) stored in `settings` table
- [x] Timezone: default to system local; revisit if override is needed

### Phase 7 — Polish
- [ ] Icon/theming for light + dark panel themes
- [ ] Error handling / toast for DB failures
- [ ] Idle/lock-screen behavior — open question, not yet decided: should a
      running session pause on screen lock, or is "runs until explicitly
      stopped" absolute? Revisit once basic tracking works.

### Phase 8 — Packaging
- [ ] Release build, install instructions
- [ ] Distribution (COPR/AUR/etc.) — TBD, low priority
