// SPDX-License-Identifier: MIT

//! Applet shell (Phase 2, see TASKS.md): a panel icon that opens a popup
//! backed by the `db` module. No timers, no task management UI yet — this
//! phase is about proving the popup renders whatever `db::list_tasks`
//! returns, nothing more.

use cosmic::iced::platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::{Limits, Subscription, Task, window::Id};
use cosmic::prelude::*;
use cosmic::widget;

use crate::db;

/// The application model stores app-specific state used to describe its
/// interface and drive its logic.
pub struct AppModel {
    /// Application state which is managed by the COSMIC runtime.
    core: cosmic::Core,
    /// The popup id, if the popup is currently open.
    popup: Option<Id>,
    /// `None` if opening the database failed — the popup falls back to an
    /// error message rather than panicking the whole applet over it.
    db: Option<rusqlite::Connection>,
    /// Cached from the last `db::list_tasks` call; refreshed whenever the
    /// popup opens.
    tasks: Vec<db::Task>,
}

/// Messages emitted by the application and its widgets.
#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    PopupClosed(Id),
}

impl AppModel {
    /// Re-reads the task list from the database, if it's open. Logs and
    /// leaves `self.tasks` untouched on query failure — Phase 7 will wire
    /// this up to a user-visible toast.
    fn refresh_tasks(&mut self) {
        let Some(conn) = self.db.as_ref() else {
            return;
        };
        match db::list_tasks(conn, false) {
            Ok(tasks) => self.tasks = tasks,
            Err(err) => eprintln!("cosmic-time-tracker: failed to list tasks: {err}"),
        }
    }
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
            db,
            tasks: Vec::new(),
        };
        app.refresh_tasks();

        (app, Task::none())
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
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

    /// The popup shown when the panel icon is clicked: whatever `db` has
    /// for tasks right now, or an explanation if there's nothing to show.
    fn view_window(&self, _id: Id) -> Element<'_, Self::Message> {
        let mut children: Vec<Element<'_, Self::Message>> = Vec::new();

        if self.db.is_none() {
            children.push(
                widget::text::body("Couldn't open the task database — see logs").into(),
            );
        } else if self.tasks.is_empty() {
            children.push(
                widget::text::body("No tasks yet — task management coming soon").into(),
            );
        } else {
            for task in &self.tasks {
                children.push(widget::text::body(task.name.clone()).into());
            }
        }

        let content = widget::column(children).padding(12).spacing(8);

        self.core.applet.popup_container(content).into()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        // No live updates yet — the per-second tracking timer lands in a
        // later phase once there's task/session state to drive it.
        Subscription::none()
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::TogglePopup => {
                return if let Some(p) = self.popup.take() {
                    destroy_popup(p)
                } else {
                    self.refresh_tasks();

                    let new_id = Id::unique();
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
                }
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                }
            }
        }
        Task::none()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}
