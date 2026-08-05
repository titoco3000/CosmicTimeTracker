// SPDX-License-Identifier: MIT

//! cosmic-time-tracker: a COSMIC panel applet for tracking time on tasks.
//!
//! See TASKS.md for the phased plan and idea.md for the original concept.

mod app;
// The session-editing API (edit_session/delete_session/add_manual_session/
// list_sessions_for_task/Session, plus Error::Overlap and
// WeekStart::Sunday) isn't wired into the UI yet — that's Phase 5/6.
// Silence not-yet-used warnings until then rather than leaving them
// accumulate as noise.
#[allow(dead_code, unused_imports)]
mod db;

fn main() -> cosmic::iced::Result {
    // Starts the applet's event loop with `()` as the application's flags.
    cosmic::applet::run::<app::AppModel>(())
}
