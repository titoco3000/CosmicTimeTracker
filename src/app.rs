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

/// Hardcoded until Phase 6 reads it from the `settings` table.
const WEEK_START: db::WeekStart = db::WeekStart::Monday;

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
    /// Tracker view: non-archived tasks only.
    rows: Vec<TaskRow>,
    /// Task-manager view: every task, archived included.
    manager_rows: Vec<ManagerRow>,
    /// Draft fields for the "add a task" form.
    new_task_name: String,
    new_task_period: db::Period,
    /// `Some` while a manager row is in edit mode.
    editing: Option<EditingTask>,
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
            let period_total_secs = db::total_for_task(conn, task.id, period, WEEK_START)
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
                let total = db::total_for_task(conn, task.id, period, WEEK_START).unwrap_or_else(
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

        let toggle_label = if row.open_since.is_some() {
            "Stop"
        } else {
            "Start"
        };
        let toggle_button =
            widget::button::text(toggle_label).on_press(Message::ToggleTracking(row.task.id));

        widget::column(vec![
            name.into(),
            timer,
            total_line.into(),
            toggle_button.into(),
        ])
        .spacing(4)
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
            for row in &self.rows {
                children.push(self.view_row(row));
            }
        }

        children.push(
            widget::button::text("More")
                .on_press(Message::OpenTaskManager)
                .into(),
        );

        widget::column(children).padding(12).spacing(12).into()
    }

    fn view_task_manager(&self) -> Element<'_, Message> {
        let mut children: Vec<Element<'_, Message>> = Vec::new();

        children.push(widget::text::title4("Task management").into());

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
        children.push(
            widget::button::text("Add task")
                .on_press(Message::AddTask)
                .into(),
        );

        children.push(widget::text::caption("Tasks").into());
        if self.manager_rows.is_empty() {
            children.push(widget::text::body("No tasks yet — add one above").into());
        } else {
            for row in &self.manager_rows {
                children.push(self.view_manager_row(row));
            }
        }

        children.push(
            widget::button::text("Back")
                .on_press(Message::BackToTasks)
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
                        widget::button::text("Save").on_press(Message::SaveEdit).into(),
                        widget::button::text("Cancel")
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

        let totals_line = widget::text::caption(
            row.totals
                .iter()
                .map(|(period, secs)| format!("{}: {}", period.short_label(), format_human(*secs)))
                .collect::<Vec<_>>()
                .join(" · "),
        );

        let (archive_label, archive_message) = if row.task.archived {
            ("Unarchive", Message::UnarchiveTask(row.task.id))
        } else {
            ("Archive", Message::ArchiveTask(row.task.id))
        };

        widget::column(vec![
            widget::text::body(title).into(),
            totals_line.into(),
            widget::row(vec![
                widget::button::text("Edit")
                    .on_press(Message::StartEditTask(row.task.id))
                    .into(),
                widget::button::text(archive_label)
                    .on_press(archive_message)
                    .into(),
            ])
            .spacing(8)
            .into(),
        ])
        .spacing(4)
        .into()
    }
}

/// A row of small buttons, one per `db::Period`, for picking a task's
/// `main_metric`. The selected period's label is bracketed.
fn period_selector(
    selected: db::Period,
    on_select: impl Fn(db::Period) -> Message + Copy + 'static,
) -> Element<'static, Message> {
    let buttons = db::Period::ALL
        .into_iter()
        .map(|period| {
            let label = if period == selected {
                format!("[{}]", period.short_label())
            } else {
                period.short_label().to_string()
            };
            widget::button::text(label)
                .on_press(on_select(period))
                .into()
        })
        .collect::<Vec<Element<'static, Message>>>();

    widget::row(buttons).spacing(4).into()
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    /// Unique identifier in RDNN (reverse domain name notation) format.
    const APP_ID: &'static str = "com.20dash.CosmicAppletTimeTracker";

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

        let mut app = AppModel {
            core,
            popup: None,
            popup_view: PopupView::default(),
            db,
            rows: Vec::new(),
            manager_rows: Vec::new(),
            new_task_name: String::new(),
            new_task_period: db::Period::Day,
            editing: None,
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
                self.editing = None;
                self.refresh_manager_tasks();
            }
            Message::BackToTasks => {
                self.popup_view = PopupView::Tasks;
                self.editing = None;
                self.refresh_tasks();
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
            rows: Vec::new(),
            manager_rows: Vec::new(),
            new_task_name: String::new(),
            new_task_period: db::Period::Day,
            editing: None,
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
}
