# Task Breakdown

Working plan for `cosmic-time-tracker`, a COSMIC panel applet. See `idea.md` for
the original concept. This file is the up-to-date reference — update it as
decisions change instead of re-deriving them from chat history.

## Picking back up — as of 2026-08-05

Phases 0-1 are committed (see git log). Phase 2 is committed (`10b1a68`).
Phase 3 (main panel UX) is code-complete, not yet committed:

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
- "More" button → `Message::OpenTaskManager` → `iced::window::open(..)`,
  a real second top-level window (not a layer-shell popup), dispatched in
  `view_window` by comparing the `window::Id` against `self.task_manager`.
  Its content is a placeholder ("Coming in Phase 4") — Phase 4 fills in
  the actual add/edit/archive UI.
- Verified automatically: `cargo build`/`cargo build --release`/
  `cargo test` all clean (20 unit tests, including new ones for
  `format_hms`/`format_human` and `db::open_session_start`), and
  `timeout 5 ./target/release/cosmic-time-tracker` runs standalone for 5s
  with no panic/stderr output.
- **Not yet verified visually** (same reason as Phase 2 — restarting
  `cosmic-panel` touches the live desktop, left as a manual step):
  binary reinstalled to `~/.local/bin/cosmic-time-tracker`. After
  restarting the panel (or logging out/in), click the icon and confirm
  the empty-state text still shows (still no task-creation UI — that's
  Phase 4), then click "More" and confirm a second window opens showing
  "Task management — Coming in Phase 4".

Loose end, not urgent: `sudo dnf install wayland-devel libxkbcommon-devel
mesa-libEGL-devel fontconfig-devel freetype-devel expat-devel` so future
builds don't need `scripts/setup-dev-sysroot.sh`'s no-sudo workaround.

Next: **Phase 4 — Task management window**. This is where `create_task`,
`edit_task`, and `archive_task` first get callers, so the "no tasks yet"
empty state finally becomes testable end-to-end (add a task, watch it
appear in the popup with a working Start/Stop button).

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
- [x] "More" button → opens task management window (real top-level
      `iced::window::open`, not a popup; content is a Phase 4 placeholder)

### Phase 4 — Task management window
- [ ] Add / remove / edit tasks (name, main_metric)
- [ ] View totals per task across all periods

### Phase 5 — Session log / manual editing
- [ ] List sessions for a task, filterable by date range
- [ ] Inline edit of start/end with overlap-violation error surfaced in UI
- [ ] Delete session
- [ ] Add manual session (backfill)

### Phase 6 — Settings
- [ ] `week_start` (Mon/Sun) stored in `settings` table
- [ ] Timezone: default to system local; revisit if override is needed

### Phase 7 — Polish
- [ ] Icon/theming for light + dark panel themes
- [ ] Error handling / toast for DB failures
- [ ] Idle/lock-screen behavior — open question, not yet decided: should a
      running session pause on screen lock, or is "runs until explicitly
      stopped" absolute? Revisit once basic tracking works.

### Phase 8 — Packaging
- [ ] Release build, install instructions
- [ ] Distribution (COPR/AUR/etc.) — TBD, low priority
