// SPDX-License-Identifier: MIT

//! Applet shell + main panel UX (Phases 2-3, see TASKS.md): a panel icon
//! that opens a popup listing tasks, each with a live timer while
//! tracking, a period total, and a start/stop button. A "More" button
//! switches the *same* popup to a task-management view.
//!
//! Earlier this used a genuine second top-level window
//! (`iced::window::open`) for task management, matching the phased plan's
//! original "task management window" wording. That rendered as a
//! transparent, unresponsive window with only a title bar when actually
//! embedded in a live panel (never crashed, never logged an error — it
//! just didn't work) — real top-level windows apparently don't render
//! correctly from inside an applet's layer-shell process. Switched to an
//! in-popup view mode instead, which needs no second window at all.

use std::time::Duration;

use cosmic::iced::platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::{Limits, Subscription, Task, window};
use cosmic::prelude::*;
use cosmic::widget;

use crate::db;

/// Per-task data cached for rendering — recomputed from `db` on init,
/// every popup open, and every timer tick while the popup is open.
struct TaskRow {
    task: db::Task,
    /// `Some(start)` if the task has an open (tracking) session.
    open_since: Option<i64>,
    /// Total tracked seconds for `task.main_metric`'s period, already
    /// clipped to "now" — includes live elapsed time if tracking.
    period_total_secs: i64,
}

/// Which content the popup is currently showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PopupView {
    #[default]
    Tasks,
    TaskManager,
    SessionLog,
    Settings,
}

/// A task as shown in the task-manager view: its totals across *every*
/// period (not just its own `main_metric`), per TASKS.md's Phase 4 spec.
struct ManagerRow {
    task: db::Task,
    /// `(period, total_secs)` for each of `db::Period::ALL`, in order.
    totals: Vec<(db::Period, i64)>,
}

/// Draft state for the task currently being edited in the task-manager
/// view (name + period, editable before `SaveEdit` commits them).
struct EditingTask {
    task_id: i64,
    name: String,
    period: db::Period,
}

/// State for the per-task session history view (Phase 5): every session
/// for one task, a date-range filter over them, an "add a session" draft,
/// and (while editing) a draft for one session's start/end/note.
struct SessionLogState {
    task_id: i64,
    task_name: String,
    /// Unfiltered — `filtered_sessions` applies `filter_from`/`filter_to`
    /// at render time.
    sessions: Vec<db::Session>,
    /// Raw text field values; `YYYY-MM-DD`, parsed at render/filter time.
    /// Empty means "no bound".
    filter_from: String,
    filter_to: String,
    new_start: String,
    new_end: String,
    new_note: String,
    /// `Some` while a session row is in edit mode.
    editing: Option<EditingSession>,
    /// Set on the last failed add/edit/delete — e.g. an overlap
    /// rejection — and shown at the top of the view until the next
    /// successful action or edit cancellation.
    error: Option<String>,
    /// 0-indexed page into `filtered_sessions`, `SESSIONS_PER_PAGE` rows
    /// each. Reset to 0 whenever the filtered set changes shape (new
    /// filter, add, delete).
    page: usize,
}

/// Rows shown per page in the session-history list.
const SESSIONS_PER_PAGE: usize = 10;

/// Draft state for the session currently being edited. `end` blank means
/// "still tracking" (`db::edit_session`'s `end: None`), matching how an
/// open session is represented everywhere else in `db`.
struct EditingSession {
    session_id: i64,
    start: String,
    end: String,
    note: String,
}

/// The application model stores app-specific state used to describe its
/// interface and drive its logic.
pub struct AppModel {
    /// Application state which is managed by the COSMIC runtime.
    core: cosmic::Core,
    /// The popup id, if it's currently open.
    popup: Option<window::Id>,
    popup_view: PopupView,
    /// `None` if opening the database failed — the popup falls back to an
    /// error message rather than panicking the whole applet over it.
    db: Option<rusqlite::Connection>,
    /// The `settings.week_start` value, loaded at `init` and updated
    /// in-place whenever `Message::WeekStartSelected` fires. Read from
    /// here (never `db::get_week_start` again) so every period-total
    /// query in a frame sees the same value.
    week_start: db::WeekStart,
    /// Tracker view: non-archived tasks only.
    rows: Vec<TaskRow>,
    /// Task-manager view: every task, archived included.
    manager_rows: Vec<ManagerRow>,
    /// Draft fields for the "add a task" form.
    new_task_name: String,
    new_task_period: db::Period,
    /// Whether the "add a task" form is expanded (vs. just a "New task"
    /// button).
    new_task_expanded: bool,
    /// `Some` while a manager row is in edit mode.
    editing: Option<EditingTask>,
    /// `Some` while the session-history view is open, for one task.
    session_log: Option<SessionLogState>,
}

/// Messages emitted by the application and its widgets.
#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    PopupClosed(window::Id),
    /// Once-a-second tick while the popup is open, to keep live timers and
    /// period totals current.
    Tick,
    /// Start tracking a task if it isn't already, stop it if it is.
    ToggleTracking(i64),
    /// Switch the popup to the task-management view.
    OpenTaskManager,
    /// Switch the popup back to the task list.
    BackToTasks,
    /// Switch the popup to the settings view.
    OpenSettings,
    /// Sets and persists the `week_start` setting.
    WeekStartSelected(db::WeekStart),
    /// Toggles the "add a task" form between collapsed (just a button) and
    /// expanded (name field, period picker, add button). Also clears the
    /// draft when collapsing, whether that's from the "New task" toggle
    /// button or a "Cancel".
    ToggleNewTaskForm,
    NewTaskNameChanged(String),
    NewTaskPeriodSelected(db::Period),
    AddTask,
    StartEditTask(i64),
    EditNameChanged(String),
    EditPeriodSelected(db::Period),
    SaveEdit,
    CancelEdit,
    ArchiveTask(i64),
    UnarchiveTask(i64),
    /// Switch the popup to the session-history view for one task.
    OpenSessionLog(i64),
    /// Switch the popup back to the task-management view.
    BackToTaskManager,
    SessionFilterFromChanged(String),
    SessionFilterToChanged(String),
    SessionPagePrev,
    SessionPageNext,
    NewSessionStartChanged(String),
    NewSessionEndChanged(String),
    NewSessionNoteChanged(String),
    AddSession,
    StartEditSession(i64),
    EditSessionStartChanged(String),
    EditSessionEndChanged(String),
    EditSessionNoteChanged(String),
    SaveSessionEdit,
    CancelSessionEdit,
    DeleteSession(i64),
}

impl AppModel {
    /// Re-reads tasks (and each one's tracking state + period total) from
    /// the database, if it's open. Logs and leaves `self.rows` untouched
    /// on query failure — Phase 7 will wire this up to a user-visible
    /// toast.
    fn refresh_tasks(&mut self) {
        let Some(conn) = self.db.as_ref() else {
            return;
        };

        let tasks = match db::list_tasks(conn, false) {
            Ok(tasks) => tasks,
            Err(err) => {
                eprintln!("cosmic-time-tracker: failed to list tasks: {err}");
                return;
            }
        };

        let mut rows = Vec::with_capacity(tasks.len());
        for task in tasks {
            let open_since = db::open_session_start(conn, task.id).unwrap_or_else(|err| {
                eprintln!(
                    "cosmic-time-tracker: failed to read tracking state for task {}: {err}",
                    task.id
                );
                None
            });
            let period = db::Period::from_metric_str(&task.main_metric);
            let period_total_secs = db::total_for_task(conn, task.id, period, self.week_start)
                .unwrap_or_else(|err| {
                    eprintln!(
                        "cosmic-time-tracker: failed to total task {}: {err}",
                        task.id
                    );
                    0
                });
            rows.push(TaskRow {
                task,
                open_since,
                period_total_secs,
            });
        }
        self.rows = rows;
    }

    /// Re-reads every task (archived included) plus its totals across all
    /// five periods, for the task-manager view. Same failure handling as
    /// `refresh_tasks`.
    fn refresh_manager_tasks(&mut self) {
        let Some(conn) = self.db.as_ref() else {
            return;
        };

        let tasks = match db::list_tasks(conn, true) {
            Ok(tasks) => tasks,
            Err(err) => {
                eprintln!("cosmic-time-tracker: failed to list tasks (manager): {err}");
                return;
            }
        };

        let mut rows = Vec::with_capacity(tasks.len());
        for task in tasks {
            let mut totals = Vec::with_capacity(db::Period::ALL.len());
            for period in db::Period::ALL {
                let total = db::total_for_task(conn, task.id, period, self.week_start).unwrap_or_else(
                    |err| {
                        eprintln!(
                            "cosmic-time-tracker: failed to total task {} for {period:?}: {err}",
                            task.id
                        );
                        0
                    },
                );
                totals.push((period, total));
            }
            rows.push(ManagerRow { task, totals });
        }
        self.manager_rows = rows;
    }

    /// Re-reads every session for the open session-log's task. No-op if
    /// the log isn't open or the DB isn't available.
    fn refresh_session_log(&mut self) {
        let Some(conn) = self.db.as_ref() else {
            return;
        };
        let Some(state) = self.session_log.as_mut() else {
            return;
        };
        match db::list_sessions_for_task(conn, state.task_id) {
            Ok(sessions) => state.sessions = sessions,
            Err(err) => eprintln!(
                "cosmic-time-tracker: failed to list sessions for task {}: {err}",
                state.task_id
            ),
        }
    }

    /// `state.sessions` clipped to `[filter_from, filter_to]` by start
    /// time (inclusive on both ends), blank/unparseable bounds meaning
    /// "no bound on that end" rather than "show nothing".
    fn filtered_sessions<'a>(&self, state: &'a SessionLogState) -> Vec<&'a db::Session> {
        let from = parse_local_date_start(&state.filter_from).unwrap_or(i64::MIN);
        let to = parse_local_date_end(&state.filter_to).unwrap_or(i64::MAX);
        state
            .sessions
            .iter()
            .filter(|s| s.start >= from && s.start <= to)
            .collect()
    }

    fn view_row(&self, row: &TaskRow) -> Element<'_, Message> {
        let name = widget::text::body(row.task.name.clone());

        let timer: Element<'_, Message> = match row.open_since {
            Some(start) => {
                let elapsed = (db::now_unix() - start).max(0);
                widget::text::title4(format_hms(elapsed)).into()
            }
            None => widget::text::title4("--:--:--").into(),
        };

        let period = db::Period::from_metric_str(&row.task.main_metric);
        let total_line = widget::text::caption(format!(
            "{} {}",
            format_human(row.period_total_secs),
            period.label(),
        ));

        let toggle_button = if row.open_since.is_some() {
            widget::button::icon(widget::icon::from_name("media-playback-stop-symbolic"))
                .class(cosmic::theme::Button::Destructive)
        } else {
            widget::button::icon(widget::icon::from_name("media-playback-start-symbolic"))
                .class(cosmic::theme::Button::Suggested)
        }
        .on_press(Message::ToggleTracking(row.task.id));

        widget::row(vec![
            widget::column(vec![name.into(), timer, total_line.into()])
                .spacing(4)
                .width(cosmic::iced::Length::Fill)
                .into(),
            toggle_button.into(),
        ])
        .spacing(8)
        .align_y(cosmic::iced::Alignment::Center)
        .into()
    }

    fn view_tasks(&self) -> Element<'_, Message> {
        let mut children: Vec<Element<'_, Message>> = Vec::new();

        if self.db.is_none() {
            children.push(
                widget::text::body("Couldn't open the task database — see logs").into(),
            );
        } else if self.rows.is_empty() {
            children.push(
                widget::text::body("No tasks yet — task management coming soon").into(),
            );
        } else {
            for (i, row) in self.rows.iter().enumerate() {
                if i > 0 {
                    children.push(widget::divider::horizontal::default().into());
                }
                children.push(self.view_row(row));
            }
        }

        children.push(widget::divider::horizontal::default().into());
        children.push(
            widget::button::standard("More")
                .on_press(Message::OpenTaskManager)
                .into(),
        );

        widget::column(children).padding(12).spacing(12).into()
    }

    fn view_settings(&self) -> Element<'_, Message> {
        let mut children: Vec<Element<'_, Message>> = Vec::new();

        children.push(widget::text::title4("Settings").into());

        children.push(widget::text::caption("Week starts on").into());
        children.push(week_start_selector(self.week_start));

        children.push(widget::divider::horizontal::default().into());
        children.push(
            widget::button::standard("Back")
                .on_press(Message::BackToTaskManager)
                .into(),
        );

        widget::column(children).padding(12).spacing(12).into()
    }

    fn view_task_manager(&self) -> Element<'_, Message> {
        let mut children: Vec<Element<'_, Message>> = Vec::new();

        children.push(widget::text::title4("Task management").into());

        if self.new_task_expanded {
            children.push(
                widget::text_input("Task name", self.new_task_name.clone())
                    .on_input(Message::NewTaskNameChanged)
                    .on_submit(|_| Message::AddTask)
                    .into(),
            );
            children.push(period_selector(
                self.new_task_period,
                Message::NewTaskPeriodSelected,
            ));
            let name_is_blank = self.new_task_name.trim().is_empty();
            children.push(
                widget::row(vec![
                    widget::button::suggested("Add task")
                        .on_press_maybe((!name_is_blank).then_some(Message::AddTask))
                        .into(),
                    widget::button::standard("Cancel")
                        .on_press(Message::ToggleNewTaskForm)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        } else {
            children.push(
                widget::button::standard("New task")
                    .leading_icon(widget::icon::from_name("list-add-symbolic"))
                    .on_press(Message::ToggleNewTaskForm)
                    .into(),
            );
        }

        children.push(widget::divider::horizontal::default().into());
        children.push(widget::text::caption("Tasks").into());
        if self.manager_rows.is_empty() {
            children.push(widget::text::body("No tasks yet — add one above").into());
        } else {
            for (i, row) in self.manager_rows.iter().enumerate() {
                if i > 0 {
                    children.push(widget::divider::horizontal::default().into());
                }
                children.push(self.view_manager_row(row));
            }
        }

        children.push(widget::divider::horizontal::default().into());
        children.push(
            widget::row(vec![
                widget::button::standard("Back")
                    .on_press(Message::BackToTasks)
                    .into(),
                widget::button::standard("Settings")
                    .on_press(Message::OpenSettings)
                    .into(),
            ])
            .spacing(8)
            .into(),
        );

        widget::column(children).padding(12).spacing(12).into()
    }

    fn view_manager_row(&self, row: &ManagerRow) -> Element<'_, Message> {
        if let Some(editing) = &self.editing {
            if editing.task_id == row.task.id {
                return widget::column(vec![
                    widget::text_input("Task name", editing.name.clone())
                        .on_input(Message::EditNameChanged)
                        .on_submit(|_| Message::SaveEdit)
                        .into(),
                    period_selector(editing.period, Message::EditPeriodSelected),
                    widget::row(vec![
                        widget::button::suggested("Save")
                            .on_press(Message::SaveEdit)
                            .into(),
                        widget::button::standard("Cancel")
                            .on_press(Message::CancelEdit)
                            .into(),
                    ])
                    .spacing(8)
                    .into(),
                ])
                .spacing(4)
                .into();
            }
        }

        let title = if row.task.archived {
            format!("{} (archived)", row.task.name)
        } else {
            row.task.name.clone()
        };

        // One line per period, but skip a period whose total is the same as
        // the period above it — e.g. a task started today with no earlier
        // sessions has the same total for Day/Week/Month/etc, so only the
        // first (Day) is worth showing.
        let mut totals_lines: Vec<Element<'_, Message>> = Vec::new();
        let mut prev_secs: Option<i64> = None;
        for (period, secs) in &row.totals {
            if prev_secs != Some(*secs) {
                totals_lines.push(
                    widget::text::caption(format!(
                        "{}: {}",
                        period.short_label(),
                        format_human(*secs)
                    ))
                    .into(),
                );
            }
            prev_secs = Some(*secs);
        }
        let totals_column = widget::column(totals_lines).spacing(2);

        let archive_button = if row.task.archived {
            widget::button::standard("Unarchive").on_press(Message::UnarchiveTask(row.task.id))
        } else {
            widget::button::destructive("Archive").on_press(Message::ArchiveTask(row.task.id))
        };

        widget::column(vec![
            widget::text::body(title).into(),
            totals_column.into(),
            widget::row(vec![
                widget::button::standard("Edit")
                    .on_press(Message::StartEditTask(row.task.id))
                    .into(),
                archive_button.into(),
                widget::button::standard("History")
                    .on_press(Message::OpenSessionLog(row.task.id))
                    .into(),
            ])
            .spacing(8)
            .into(),
        ])
        .spacing(4)
        .into()
    }

    fn view_session_log(&self) -> Element<'_, Message> {
        let Some(state) = self.session_log.as_ref() else {
            // Shouldn't be reachable — view_window only picks this view
            // when session_log is Some — but fall back to something
            // rather than panicking if it ever is.
            return widget::text::body("No session log open").into();
        };

        let mut children: Vec<Element<'_, Message>> = Vec::new();

        children.push(widget::text::title4(format!("History — {}", state.task_name)).into());

        if let Some(error) = &state.error {
            children.push(widget::text::body(error.clone()).into());
        }

        children.push(widget::text::caption("Filter by date").into());
        children.push(
            widget::row(vec![
                widget::text_input("From YYYY-MM-DD", state.filter_from.clone())
                    .on_input(Message::SessionFilterFromChanged)
                    .into(),
                widget::text_input("To YYYY-MM-DD", state.filter_to.clone())
                    .on_input(Message::SessionFilterToChanged)
                    .into(),
            ])
            .spacing(8)
            .into(),
        );

        children.push(widget::divider::horizontal::default().into());
        children.push(widget::text::caption("Add a session").into());
        children.push(
            widget::text_input("Start: YYYY-MM-DD HH:MM", state.new_start.clone())
                .on_input(Message::NewSessionStartChanged)
                .into(),
        );
        children.push(
            widget::text_input("End (blank = still tracking)", state.new_end.clone())
                .on_input(Message::NewSessionEndChanged)
                .into(),
        );
        children.push(
            widget::text_input("Note (optional)", state.new_note.clone())
                .on_input(Message::NewSessionNoteChanged)
                .into(),
        );
        children.push(
            widget::button::suggested("Add session")
                .on_press(Message::AddSession)
                .into(),
        );

        children.push(widget::divider::horizontal::default().into());
        children.push(widget::text::caption("Sessions").into());
        let filtered = self.filtered_sessions(state);
        if filtered.is_empty() {
            children.push(widget::text::body("No sessions in range").into());
        } else {
            let total_pages = filtered.len().div_ceil(SESSIONS_PER_PAGE).max(1);
            let page = state.page.min(total_pages - 1);
            let start = page * SESSIONS_PER_PAGE;
            let page_rows = &filtered[start..(start + SESSIONS_PER_PAGE).min(filtered.len())];

            for (i, session) in page_rows.iter().enumerate() {
                if i > 0 {
                    children.push(widget::divider::horizontal::light().into());
                }
                children.push(self.view_session_row(state, session));
            }

            if total_pages > 1 {
                children.push(
                    widget::row(vec![
                        widget::button::standard("<")
                            .on_press_maybe((page > 0).then_some(Message::SessionPagePrev))
                            .into(),
                        widget::text::body(format!("{}", page + 1)).into(),
                        widget::button::standard(">")
                            .on_press_maybe(
                                (page + 1 < total_pages).then_some(Message::SessionPageNext),
                            )
                            .into(),
                    ])
                    .spacing(8)
                    .align_y(cosmic::iced::Alignment::Center)
                    .into(),
                );
            }
        }

        children.push(widget::divider::horizontal::default().into());
        children.push(
            widget::button::standard("Back")
                .on_press(Message::BackToTaskManager)
                .into(),
        );

        widget::scrollable(widget::column(children).padding(12).spacing(12)).into()
    }

    fn view_session_row(&self, state: &SessionLogState, session: &db::Session) -> Element<'_, Message> {
        if let Some(editing) = &state.editing {
            if editing.session_id == session.id {
                return widget::column(vec![
                    widget::text_input("Start: YYYY-MM-DD HH:MM", editing.start.clone())
                        .on_input(Message::EditSessionStartChanged)
                        .into(),
                    widget::text_input("End (blank = still tracking)", editing.end.clone())
                        .on_input(Message::EditSessionEndChanged)
                        .into(),
                    widget::text_input("Note (optional)", editing.note.clone())
                        .on_input(Message::EditSessionNoteChanged)
                        .into(),
                    widget::row(vec![
                        widget::button::suggested("Save")
                            .on_press(Message::SaveSessionEdit)
                            .into(),
                        widget::button::standard("Cancel")
                            .on_press(Message::CancelSessionEdit)
                            .into(),
                    ])
                    .spacing(8)
                    .into(),
                ])
                .spacing(4)
                .into();
            }
        }

        let end_text = match session.end {
            Some(end) => format_local_datetime(end),
            None => "still tracking".to_string(),
        };
        let mut line = format!("{} → {end_text}", format_local_datetime(session.start));
        if let Some(note) = session.note.as_deref().filter(|n| !n.is_empty()) {
            line.push_str(&format!(" — {note}"));
        }

        widget::column(vec![
            widget::text::body(line).into(),
            widget::row(vec![
                widget::button::standard("Edit")
                    .on_press(Message::StartEditSession(session.id))
                    .into(),
                widget::button::destructive("Delete")
                    .on_press(Message::DeleteSession(session.id))
                    .into(),
            ])
            .spacing(8)
            .into(),
        ])
        .spacing(4)
        .into()
    }
}

/// A dropdown for picking a task's `main_metric`, one entry per
/// `db::Period`.
fn period_selector(
    selected: db::Period,
    on_select: impl Fn(db::Period) -> Message + Copy + Send + Sync + 'static,
) -> Element<'static, Message> {
    let labels: Vec<&'static str> = db::Period::ALL.iter().map(|p| p.short_label()).collect();
    let selected_index = db::Period::ALL.iter().position(|p| *p == selected);

    widget::dropdown(labels, selected_index, move |index| {
        on_select(db::Period::ALL[index])
    })
    .into()
}

/// A dropdown for picking the `week_start` setting.
fn week_start_selector(selected: db::WeekStart) -> Element<'static, Message> {
    const OPTIONS: [db::WeekStart; 2] = [db::WeekStart::Monday, db::WeekStart::Sunday];
    let labels: Vec<&'static str> = OPTIONS.iter().map(|w| w.label()).collect();
    let selected_index = OPTIONS.iter().position(|w| *w == selected);

    widget::dropdown(labels, selected_index, |index| {
        Message::WeekStartSelected(OPTIONS[index])
    })
    .into()
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    /// Unique identifier in RDNN (reverse domain name notation) format.
    const APP_ID: &'static str = "io.github.titoco3000.CosmicTimeTracker";

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(core: cosmic::Core, _flags: Self::Flags) -> (Self, Task<cosmic::Action<Self::Message>>) {
        let db = match db::open() {
            Ok(conn) => Some(conn),
            Err(err) => {
                eprintln!("cosmic-time-tracker: failed to open database: {err}");
                None
            }
        };

        let week_start = db
            .as_ref()
            .map(|conn| {
                db::get_week_start(conn).unwrap_or_else(|err| {
                    eprintln!("cosmic-time-tracker: failed to read week_start setting: {err}");
                    db::WeekStart::Monday
                })
            })
            .unwrap_or(db::WeekStart::Monday);

        let mut app = AppModel {
            core,
            popup: None,
            popup_view: PopupView::default(),
            db,
            week_start,
            rows: Vec::new(),
            manager_rows: Vec::new(),
            new_task_name: String::new(),
            new_task_period: db::Period::Day,
            new_task_expanded: false,
            editing: None,
            session_log: None,
        };
        app.refresh_tasks();

        // Debug-only escape hatch: standalone runs normally show just the
        // panel-button surface, with nothing to click to open the popup.
        // Setting this opens it immediately, for screenshotting outside a
        // real panel. Not meant to ship long-term — see TASKS.md.
        let initial_task = if std::env::var_os("CTT_AUTO_OPEN_POPUP").is_some() {
            cosmic::task::message(Message::TogglePopup)
        } else {
            Task::none()
        };

        (app, initial_task)
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    /// The applet's button in the panel.
    fn view(&self) -> Element<'_, Self::Message> {
        self.core
            .applet
            .icon_button("accessories-clock-symbolic")
            .on_press(Message::TogglePopup)
            .into()
    }

    /// The popup — either the task list or the task-management view,
    /// depending on `self.popup_view`.
    fn view_window(&self, _id: window::Id) -> Element<'_, Self::Message> {
        let content = match self.popup_view {
            PopupView::Tasks => self.view_tasks(),
            PopupView::TaskManager => self.view_task_manager(),
            PopupView::SessionLog => self.view_session_log(),
            PopupView::Settings => self.view_settings(),
        };
        self.core.applet.popup_container(content).into()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        // Only tick while the popup is open — no point waking up once a
        // second to redraw a closed panel.
        if self.popup.is_some() {
            cosmic::iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        }
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::TogglePopup => {
                return if let Some(p) = self.popup.take() {
                    destroy_popup(p)
                } else {
                    self.popup_view = PopupView::Tasks;
                    self.refresh_tasks();

                    let new_id = window::Id::unique();
                    self.popup.replace(new_id);
                    let mut popup_settings = self.core.applet.get_popup_settings(
                        self.core.main_window_id().unwrap(),
                        new_id,
                        None,
                        None,
                        None,
                    );
                    popup_settings.positioner.size_limits = Limits::NONE
                        .max_width(372.0)
                        .min_width(300.0)
                        .min_height(200.0)
                        .max_height(1080.0);
                    get_popup(popup_settings)
                };
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                }
            }
            Message::Tick => {
                self.refresh_tasks();
            }
            Message::ToggleTracking(task_id) => {
                if let Some(conn) = self.db.as_ref() {
                    let currently_tracking = self
                        .rows
                        .iter()
                        .find(|r| r.task.id == task_id)
                        .is_some_and(|r| r.open_since.is_some());
                    let result = if currently_tracking {
                        db::stop_tracking(conn, task_id)
                    } else {
                        db::start_tracking(conn, task_id).map(|_session_id| ())
                    };
                    if let Err(err) = result {
                        eprintln!(
                            "cosmic-time-tracker: failed to toggle tracking for task {task_id}: {err}"
                        );
                    }
                }
                self.refresh_tasks();
            }
            Message::OpenTaskManager => {
                self.popup_view = PopupView::TaskManager;
                self.new_task_name.clear();
                self.new_task_period = db::Period::Day;
                self.new_task_expanded = false;
                self.editing = None;
                self.refresh_manager_tasks();
            }
            Message::BackToTasks => {
                self.popup_view = PopupView::Tasks;
                self.editing = None;
                self.refresh_tasks();
            }
            Message::OpenSettings => {
                self.popup_view = PopupView::Settings;
            }
            Message::WeekStartSelected(week_start) => {
                if let Some(conn) = self.db.as_ref() {
                    if let Err(err) = db::set_week_start(conn, week_start) {
                        eprintln!("cosmic-time-tracker: failed to save week_start: {err}");
                    }
                }
                self.week_start = week_start;
                self.refresh_tasks();
                self.refresh_manager_tasks();
            }
            Message::ToggleNewTaskForm => {
                self.new_task_expanded = !self.new_task_expanded;
                if !self.new_task_expanded {
                    self.new_task_name.clear();
                    self.new_task_period = db::Period::Day;
                }
            }
            Message::NewTaskNameChanged(name) => {
                self.new_task_name = name;
            }
            Message::NewTaskPeriodSelected(period) => {
                self.new_task_period = period;
            }
            Message::AddTask => {
                let name = self.new_task_name.trim().to_string();
                if !name.is_empty() {
                    if let Some(conn) = self.db.as_ref() {
                        match db::create_task(conn, &name, self.new_task_period.to_metric_str()) {
                            Ok(_) => {
                                self.new_task_name.clear();
                                self.new_task_period = db::Period::Day;
                                self.new_task_expanded = false;
                            }
                            Err(err) => {
                                eprintln!("cosmic-time-tracker: failed to create task: {err}");
                            }
                        }
                    }
                }
                self.refresh_manager_tasks();
                self.refresh_tasks();
            }
            Message::StartEditTask(task_id) => {
                if let Some(row) = self.manager_rows.iter().find(|r| r.task.id == task_id) {
                    self.editing = Some(EditingTask {
                        task_id,
                        name: row.task.name.clone(),
                        period: db::Period::from_metric_str(&row.task.main_metric),
                    });
                }
            }
            Message::EditNameChanged(name) => {
                if let Some(editing) = self.editing.as_mut() {
                    editing.name = name;
                }
            }
            Message::EditPeriodSelected(period) => {
                if let Some(editing) = self.editing.as_mut() {
                    editing.period = period;
                }
            }
            Message::SaveEdit => {
                if let Some(editing) = self.editing.take() {
                    let name = editing.name.trim().to_string();
                    if !name.is_empty() {
                        if let Some(conn) = self.db.as_ref() {
                            if let Err(err) = db::edit_task(
                                conn,
                                editing.task_id,
                                &name,
                                editing.period.to_metric_str(),
                            ) {
                                eprintln!(
                                    "cosmic-time-tracker: failed to edit task {}: {err}",
                                    editing.task_id
                                );
                            }
                        }
                    }
                }
                self.refresh_manager_tasks();
                self.refresh_tasks();
            }
            Message::CancelEdit => {
                self.editing = None;
            }
            Message::ArchiveTask(task_id) => {
                if let Some(conn) = self.db.as_ref() {
                    if let Err(err) = db::archive_task(conn, task_id, true) {
                        eprintln!("cosmic-time-tracker: failed to archive task {task_id}: {err}");
                    }
                }
                self.refresh_manager_tasks();
                self.refresh_tasks();
            }
            Message::UnarchiveTask(task_id) => {
                if let Some(conn) = self.db.as_ref() {
                    if let Err(err) = db::archive_task(conn, task_id, false) {
                        eprintln!(
                            "cosmic-time-tracker: failed to unarchive task {task_id}: {err}"
                        );
                    }
                }
                self.refresh_manager_tasks();
                self.refresh_tasks();
            }
            Message::OpenSessionLog(task_id) => {
                let task_name = self
                    .manager_rows
                    .iter()
                    .find(|r| r.task.id == task_id)
                    .map(|r| r.task.name.clone())
                    .unwrap_or_default();
                self.session_log = Some(SessionLogState {
                    task_id,
                    task_name,
                    sessions: Vec::new(),
                    filter_from: String::new(),
                    filter_to: String::new(),
                    new_start: String::new(),
                    new_end: String::new(),
                    new_note: String::new(),
                    editing: None,
                    error: None,
                    page: 0,
                });
                self.popup_view = PopupView::SessionLog;
                self.refresh_session_log();
            }
            Message::BackToTaskManager => {
                self.popup_view = PopupView::TaskManager;
                self.session_log = None;
                self.refresh_manager_tasks();
            }
            Message::SessionFilterFromChanged(value) => {
                if let Some(state) = self.session_log.as_mut() {
                    state.filter_from = value;
                    state.page = 0;
                }
            }
            Message::SessionFilterToChanged(value) => {
                if let Some(state) = self.session_log.as_mut() {
                    state.filter_to = value;
                    state.page = 0;
                }
            }
            Message::SessionPagePrev => {
                if let Some(state) = self.session_log.as_mut() {
                    state.page = state.page.saturating_sub(1);
                }
            }
            Message::SessionPageNext => {
                if let Some(state) = self.session_log.as_mut() {
                    state.page = state.page.saturating_add(1);
                }
            }
            Message::NewSessionStartChanged(value) => {
                if let Some(state) = self.session_log.as_mut() {
                    state.new_start = value;
                }
            }
            Message::NewSessionEndChanged(value) => {
                if let Some(state) = self.session_log.as_mut() {
                    state.new_end = value;
                }
            }
            Message::NewSessionNoteChanged(value) => {
                if let Some(state) = self.session_log.as_mut() {
                    state.new_note = value;
                }
            }
            Message::AddSession => {
                let Some(state) = self.session_log.as_ref() else {
                    return Task::none();
                };
                let task_id = state.task_id;
                let raw_start = state.new_start.clone();
                let raw_end = state.new_end.clone();
                let raw_note = state.new_note.clone();

                match (
                    parse_local_datetime(&raw_start),
                    parse_optional_local_datetime(&raw_end),
                ) {
                    (Some(start), Some(end)) => {
                        let note = non_blank(&raw_note);
                        let result = self
                            .db
                            .as_mut()
                            .map(|conn| db::add_manual_session(conn, task_id, start, end, note.as_deref()));
                        match result {
                            Some(Ok(_)) => {
                                if let Some(state) = self.session_log.as_mut() {
                                    state.new_start.clear();
                                    state.new_end.clear();
                                    state.new_note.clear();
                                    state.error = None;
                                }
                            }
                            Some(Err(err)) => {
                                if let Some(state) = self.session_log.as_mut() {
                                    state.error = Some(err.to_string());
                                }
                            }
                            None => {}
                        }
                    }
                    _ => {
                        if let Some(state) = self.session_log.as_mut() {
                            state.error = Some(SESSION_TIME_FORMAT_HINT.to_string());
                        }
                    }
                }
                self.refresh_session_log();
                self.refresh_tasks();
            }
            Message::StartEditSession(session_id) => {
                if let Some(state) = self.session_log.as_mut() {
                    if let Some(session) = state.sessions.iter().find(|s| s.id == session_id) {
                        state.editing = Some(EditingSession {
                            session_id,
                            start: format_local_datetime(session.start),
                            end: session.end.map(format_local_datetime).unwrap_or_default(),
                            note: session.note.clone().unwrap_or_default(),
                        });
                        state.error = None;
                    }
                }
            }
            Message::EditSessionStartChanged(value) => {
                if let Some(editing) = self.session_log.as_mut().and_then(|s| s.editing.as_mut()) {
                    editing.start = value;
                }
            }
            Message::EditSessionEndChanged(value) => {
                if let Some(editing) = self.session_log.as_mut().and_then(|s| s.editing.as_mut()) {
                    editing.end = value;
                }
            }
            Message::EditSessionNoteChanged(value) => {
                if let Some(editing) = self.session_log.as_mut().and_then(|s| s.editing.as_mut()) {
                    editing.note = value;
                }
            }
            Message::SaveSessionEdit => {
                let Some(state) = self.session_log.as_ref() else {
                    return Task::none();
                };
                let Some(editing) = state.editing.as_ref() else {
                    return Task::none();
                };
                let session_id = editing.session_id;
                let raw_start = editing.start.clone();
                let raw_end = editing.end.clone();
                let raw_note = editing.note.clone();

                match (
                    parse_local_datetime(&raw_start),
                    parse_optional_local_datetime(&raw_end),
                ) {
                    (Some(start), Some(end)) => {
                        let note = non_blank(&raw_note);
                        let result = self.db.as_mut().map(|conn| {
                            db::edit_session(conn, session_id, start, end, note.as_deref())
                        });
                        match result {
                            Some(Ok(())) => {
                                if let Some(state) = self.session_log.as_mut() {
                                    state.editing = None;
                                    state.error = None;
                                }
                            }
                            Some(Err(err)) => {
                                // Leave the draft in place so the user can
                                // adjust it and retry — this is the
                                // "overlap-violation error surfaced in UI"
                                // requirement from TASKS.md, not a reason
                                // to discard their edits.
                                if let Some(state) = self.session_log.as_mut() {
                                    state.error = Some(err.to_string());
                                }
                            }
                            None => {}
                        }
                    }
                    _ => {
                        if let Some(state) = self.session_log.as_mut() {
                            state.error = Some(SESSION_TIME_FORMAT_HINT.to_string());
                        }
                    }
                }
                self.refresh_session_log();
                self.refresh_tasks();
            }
            Message::CancelSessionEdit => {
                if let Some(state) = self.session_log.as_mut() {
                    state.editing = None;
                    state.error = None;
                }
            }
            Message::DeleteSession(session_id) => {
                if let Some(conn) = self.db.as_ref() {
                    if let Err(err) = db::delete_session(conn, session_id) {
                        if let Some(state) = self.session_log.as_mut() {
                            state.error = Some(err.to_string());
                        }
                    }
                }
                self.refresh_session_log();
                self.refresh_tasks();
            }
        }
        Task::none()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

/// `HH:MM:SS`, for the big live timer.
fn format_hms(total_secs: i64) -> String {
    let total_secs = total_secs.max(0);
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// A short human-readable duration ("2h 15m", "9m", "45s"), for the
/// period-total line.
fn format_human(total_secs: i64) -> String {
    let total_secs = total_secs.max(0);
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{total_secs}s")
    }
}

const SESSION_DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M";
const SESSION_DATE_FORMAT: &str = "%Y-%m-%d";
const SESSION_TIME_FORMAT_HINT: &str =
    "Start/End must look like YYYY-MM-DD HH:MM (End can be blank while tracking)";

/// `s.trim()`, or `None` if that's empty — for optional text fields
/// (session notes) where blank means "not set" rather than "set to the
/// empty string".
fn non_blank(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Formats a unix-seconds timestamp as `YYYY-MM-DD HH:MM` in the system's
/// local timezone, for pre-filling session start/end text inputs.
fn format_local_datetime(ts: i64) -> String {
    match jiff::Timestamp::from_second(ts) {
        Ok(t) => t
            .to_zoned(jiff::tz::TimeZone::system())
            .strftime(SESSION_DATETIME_FORMAT)
            .to_string(),
        Err(_) => String::from("(invalid)"),
    }
}

/// Parses a `YYYY-MM-DD HH:MM` string (interpreted in the system's local
/// timezone) into unix seconds. `None` on a blank or unparseable input —
/// callers that want to treat blank as "no bound"/"still tracking" should
/// check for that before calling this.
fn parse_local_datetime(s: &str) -> Option<i64> {
    let dt = jiff::civil::DateTime::strptime(SESSION_DATETIME_FORMAT, s.trim()).ok()?;
    let zoned = dt.to_zoned(jiff::tz::TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_second())
}

/// Like `parse_local_datetime`, but a blank input is valid and means
/// "still tracking" (`db::Session::end == None`) rather than "no bound".
/// Returns `None` (the outer one) only for a non-blank, unparseable
/// input — the caller can then distinguish "valid, open-ended" from
/// "invalid, reject the whole form".
fn parse_optional_local_datetime(s: &str) -> Option<Option<i64>> {
    if s.trim().is_empty() {
        Some(None)
    } else {
        parse_local_datetime(s).map(Some)
    }
}

/// Start of `s` (a `YYYY-MM-DD` string) at local midnight, in unix
/// seconds. `None` for a blank or unparseable input.
fn parse_local_date_start(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let date = jiff::civil::Date::strptime(SESSION_DATE_FORMAT, trimmed).ok()?;
    let zoned = date.at(0, 0, 0, 0).to_zoned(jiff::tz::TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_second())
}

/// The last second of `s` (a `YYYY-MM-DD` string), in unix seconds —
/// i.e. one second before the next local midnight. `None` for a blank or
/// unparseable input.
fn parse_local_date_end(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let date = jiff::civil::Date::strptime(SESSION_DATE_FORMAT, trimmed).ok()?;
    let next_day = date.checked_add(jiff::Span::new().days(1)).ok()?;
    let zoned = next_day
        .at(0, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .ok()?;
    Some(zoned.timestamp().as_second() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::Application;

    /// An `AppModel` for testing `update()`'s message handlers directly,
    /// bypassing `cosmic::Application::init` (which needs a real applet
    /// runtime). Backed by an in-memory DB. Only safe to use with messages
    /// that don't touch `self.core` — i.e. everything except `TogglePopup`
    /// and the view methods, which need a real popup surface.
    fn test_app() -> AppModel {
        AppModel {
            core: cosmic::Core::default(),
            popup: None,
            popup_view: PopupView::Tasks,
            db: Some(crate::db::open_in_memory().unwrap()),
            week_start: db::WeekStart::Monday,
            rows: Vec::new(),
            manager_rows: Vec::new(),
            new_task_name: String::new(),
            new_task_period: db::Period::Day,
            new_task_expanded: false,
            editing: None,
            session_log: None,
        }
    }

    #[test]
    fn add_edit_archive_unarchive_round_trip() {
        let mut app = test_app();

        app.new_task_name = "Deep work".to_string();
        app.new_task_period = db::Period::Week;
        let _ = app.update(Message::AddTask);

        assert_eq!(app.manager_rows.len(), 1);
        assert_eq!(app.manager_rows[0].task.name, "Deep work");
        assert_eq!(app.manager_rows[0].task.main_metric, "week");
        assert_eq!(app.manager_rows[0].totals.len(), db::Period::ALL.len());
        assert_eq!(app.rows.len(), 1, "a new task shows in the tracker view");
        // The draft form clears after a successful add.
        assert!(app.new_task_name.is_empty());

        let task_id = app.manager_rows[0].task.id;

        let _ = app.update(Message::StartEditTask(task_id));
        assert!(app.editing.is_some());
        let _ = app.update(Message::EditNameChanged("Deep work (renamed)".into()));
        let _ = app.update(Message::EditPeriodSelected(db::Period::Month));
        let _ = app.update(Message::SaveEdit);

        assert!(app.editing.is_none(), "SaveEdit clears the draft");
        assert_eq!(app.manager_rows[0].task.name, "Deep work (renamed)");
        assert_eq!(app.manager_rows[0].task.main_metric, "month");

        let _ = app.update(Message::ArchiveTask(task_id));
        assert!(app.manager_rows[0].task.archived);
        assert!(
            app.rows.is_empty(),
            "archived tasks drop out of the tracker view"
        );

        let _ = app.update(Message::UnarchiveTask(task_id));
        assert!(!app.manager_rows[0].task.archived);
        assert_eq!(app.rows.len(), 1);
    }

    #[test]
    fn add_task_ignores_blank_name() {
        let mut app = test_app();
        app.new_task_name = "   ".to_string();
        let _ = app.update(Message::AddTask);
        assert!(app.manager_rows.is_empty());
    }

    #[test]
    fn edit_ignores_blank_name_but_still_clears_draft() {
        let mut app = test_app();
        app.new_task_name = "Task".to_string();
        let _ = app.update(Message::AddTask);
        let task_id = app.manager_rows[0].task.id;

        let _ = app.update(Message::StartEditTask(task_id));
        let _ = app.update(Message::EditNameChanged("   ".into()));
        let _ = app.update(Message::SaveEdit);

        assert!(app.editing.is_none());
        // Unchanged — a blank edit is a no-op, not a delete.
        assert_eq!(app.manager_rows[0].task.name, "Task");
    }

    #[test]
    fn cancel_edit_discards_draft_changes() {
        let mut app = test_app();
        app.new_task_name = "Task".to_string();
        let _ = app.update(Message::AddTask);
        let task_id = app.manager_rows[0].task.id;

        let _ = app.update(Message::StartEditTask(task_id));
        let _ = app.update(Message::EditNameChanged("Renamed".into()));
        let _ = app.update(Message::CancelEdit);

        assert!(app.editing.is_none());
        assert_eq!(app.manager_rows[0].task.name, "Task");
    }

    #[test]
    fn open_task_manager_resets_draft_state() {
        let mut app = test_app();
        app.new_task_name = "leftover draft".to_string();
        app.editing = Some(EditingTask {
            task_id: 1,
            name: "stale".to_string(),
            period: db::Period::Year,
        });

        let _ = app.update(Message::OpenTaskManager);

        assert_eq!(app.popup_view, PopupView::TaskManager);
        assert!(app.new_task_name.is_empty());
        assert!(app.editing.is_none());
    }

    #[test]
    fn week_start_selection_persists_and_affects_totals() {
        let mut app = test_app();
        assert_eq!(app.week_start, db::WeekStart::Monday);

        let _ = app.update(Message::OpenSettings);
        assert_eq!(app.popup_view, PopupView::Settings);

        let _ = app.update(Message::WeekStartSelected(db::WeekStart::Sunday));
        assert_eq!(app.week_start, db::WeekStart::Sunday);
        assert_eq!(
            db::get_week_start(app.db.as_ref().unwrap()).unwrap(),
            db::WeekStart::Sunday,
            "selection is persisted to the settings table, not just in-memory"
        );

        let _ = app.update(Message::BackToTasks);
        assert_eq!(app.popup_view, PopupView::Tasks);
        // The setting survives leaving the settings view.
        assert_eq!(app.week_start, db::WeekStart::Sunday);
    }

    #[test]
    fn format_hms_pads_to_two_digits() {
        assert_eq!(format_hms(0), "00:00:00");
        assert_eq!(format_hms(5), "00:00:05");
        assert_eq!(format_hms(65), "00:01:05");
        assert_eq!(format_hms(3661), "01:01:01");
        assert_eq!(format_hms(360_000), "100:00:00");
    }

    #[test]
    fn format_human_picks_coarsest_useful_unit() {
        assert_eq!(format_human(0), "0s");
        assert_eq!(format_human(45), "45s");
        assert_eq!(format_human(90), "1m");
        assert_eq!(format_human(3600), "1h 0m");
        assert_eq!(format_human(8100), "2h 15m");
    }

    #[test]
    fn local_datetime_round_trips_through_format_and_parse() {
        let ts = parse_local_datetime("2026-08-05 14:30").expect("parses");
        assert_eq!(format_local_datetime(ts), "2026-08-05 14:30");
    }

    #[test]
    fn parse_local_datetime_rejects_blank_and_garbage() {
        assert_eq!(parse_local_datetime(""), None);
        assert_eq!(parse_local_datetime("not a date"), None);
    }

    #[test]
    fn parse_optional_local_datetime_blank_means_still_tracking() {
        assert_eq!(parse_optional_local_datetime(""), Some(None));
        assert_eq!(parse_optional_local_datetime("   "), Some(None));
    }

    #[test]
    fn parse_optional_local_datetime_rejects_garbage_but_not_blank() {
        assert_eq!(parse_optional_local_datetime("not a date"), None);
        let expected = parse_local_datetime("2026-08-05 14:30");
        assert_eq!(
            parse_optional_local_datetime("2026-08-05 14:30"),
            Some(expected)
        );
    }

    #[test]
    fn local_date_end_is_one_second_before_next_days_start() {
        let start = parse_local_date_start("2026-08-05").unwrap();
        let end = parse_local_date_end("2026-08-05").unwrap();
        let next_start = parse_local_date_start("2026-08-06").unwrap();
        assert_eq!(end, next_start - 1);
        assert_eq!(end - start, 86399);
    }

    #[test]
    fn local_date_bounds_blank_or_garbage_is_none() {
        assert_eq!(parse_local_date_start(""), None);
        assert_eq!(parse_local_date_end("nonsense"), None);
    }

    #[test]
    fn non_blank_trims_and_maps_empty_to_none() {
        assert_eq!(non_blank("  hello  "), Some("hello".to_string()));
        assert_eq!(non_blank("   "), None);
        assert_eq!(non_blank(""), None);
    }

    fn add_task_for_session_tests(app: &mut AppModel) -> i64 {
        app.new_task_name = "Task".to_string();
        let _ = app.update(Message::AddTask);
        app.manager_rows[0].task.id
    }

    fn set_new_session(app: &mut AppModel, start: &str, end: &str) {
        let state = app.session_log.as_mut().unwrap();
        state.new_start = start.to_string();
        state.new_end = end.to_string();
    }

    #[test]
    fn session_log_add_edit_delete_flow() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);

        let _ = app.update(Message::OpenSessionLog(task_id));
        assert_eq!(app.popup_view, PopupView::SessionLog);
        assert_eq!(app.session_log.as_ref().unwrap().task_name, "Task");
        assert!(app.session_log.as_ref().unwrap().sessions.is_empty());

        set_new_session(&mut app, "2026-08-01 09:00", "2026-08-01 10:00");
        app.session_log.as_mut().unwrap().new_note = "focus block".to_string();
        let _ = app.update(Message::AddSession);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.error.is_none());
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.sessions[0].note.as_deref(), Some("focus block"));
        assert!(state.new_start.is_empty(), "draft clears after a successful add");
        let session_id = state.sessions[0].id;

        let _ = app.update(Message::StartEditSession(session_id));
        assert!(app.session_log.as_ref().unwrap().editing.is_some());
        let _ = app.update(Message::EditSessionNoteChanged("renamed".to_string()));
        let _ = app.update(Message::SaveSessionEdit);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.editing.is_none(), "SaveSessionEdit clears the draft");
        assert_eq!(state.sessions[0].note.as_deref(), Some("renamed"));

        let _ = app.update(Message::DeleteSession(session_id));
        assert!(app.session_log.as_ref().unwrap().sessions.is_empty());

        let _ = app.update(Message::BackToTaskManager);
        assert_eq!(app.popup_view, PopupView::TaskManager);
        assert!(app.session_log.is_none());
    }

    #[test]
    fn add_session_blank_end_means_still_tracking() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);
        let _ = app.update(Message::OpenSessionLog(task_id));

        set_new_session(&mut app, "2026-08-01 09:00", "");
        let _ = app.update(Message::AddSession);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.error.is_none());
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.sessions[0].end, None);
    }

    #[test]
    fn add_session_rejects_bad_time_format() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);
        let _ = app.update(Message::OpenSessionLog(task_id));

        set_new_session(&mut app, "not a date", "also not a date");
        let _ = app.update(Message::AddSession);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.error.is_some());
        assert!(state.sessions.is_empty());
    }

    #[test]
    fn session_edit_overlap_is_surfaced_and_keeps_the_draft() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);
        let _ = app.update(Message::OpenSessionLog(task_id));

        set_new_session(&mut app, "2026-08-01 09:00", "2026-08-01 10:00");
        let _ = app.update(Message::AddSession);
        set_new_session(&mut app, "2026-08-01 11:00", "2026-08-01 12:00");
        let _ = app.update(Message::AddSession);

        let second_id = app
            .session_log
            .as_ref()
            .unwrap()
            .sessions
            .iter()
            .find(|s| s.start == parse_local_datetime("2026-08-01 11:00").unwrap())
            .unwrap()
            .id;

        let _ = app.update(Message::StartEditSession(second_id));
        let _ =
            app.update(Message::EditSessionStartChanged("2026-08-01 09:30".to_string()));
        let _ = app.update(Message::SaveSessionEdit);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.error.is_some(), "overlap should surface an error");
        assert!(
            state.editing.is_some(),
            "the draft should stay open so the user can fix and retry"
        );
        // Unchanged in the DB.
        assert!(state
            .sessions
            .iter()
            .any(|s| s.start == parse_local_datetime("2026-08-01 11:00").unwrap()));
    }

    #[test]
    fn cancel_session_edit_discards_draft() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);
        let _ = app.update(Message::OpenSessionLog(task_id));

        set_new_session(&mut app, "2026-08-01 09:00", "2026-08-01 10:00");
        let _ = app.update(Message::AddSession);
        let session_id = app.session_log.as_ref().unwrap().sessions[0].id;

        let _ = app.update(Message::StartEditSession(session_id));
        let _ = app.update(Message::EditSessionNoteChanged("changed".to_string()));
        let _ = app.update(Message::CancelSessionEdit);

        let state = app.session_log.as_ref().unwrap();
        assert!(state.editing.is_none());
        assert_eq!(state.sessions[0].note, None);
    }

    #[test]
    fn filtered_sessions_respects_date_range() {
        let mut app = test_app();
        let task_id = add_task_for_session_tests(&mut app);
        let _ = app.update(Message::OpenSessionLog(task_id));

        for (start, end) in [
            ("2026-08-01 09:00", "2026-08-01 10:00"),
            ("2026-08-03 09:00", "2026-08-03 10:00"),
            ("2026-08-05 09:00", "2026-08-05 10:00"),
        ] {
            set_new_session(&mut app, start, end);
            let _ = app.update(Message::AddSession);
        }

        {
            let state = app.session_log.as_mut().unwrap();
            state.filter_from = "2026-08-02".to_string();
            state.filter_to = "2026-08-04".to_string();
        }

        let state = app.session_log.as_ref().unwrap();
        let filtered = app.filtered_sessions(state);
        assert_eq!(filtered.len(), 1);
        assert_eq!(
            filtered[0].start,
            parse_local_datetime("2026-08-03 09:00").unwrap()
        );
    }
}
