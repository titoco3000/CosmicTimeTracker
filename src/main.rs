// SPDX-License-Identifier: MIT

//! cosmic-time-tracker: a COSMIC panel applet for tracking time on tasks.
//!
//! See TASKS.md for the phased plan and idea.md for the original concept.

mod app;
// Most of `db`'s API surface (create_task, sessions, totals) isn't wired
// into the UI yet — that lands across Phases 3-6. Silence not-yet-used
// warnings until then rather than leaving them accumulate as noise.
#[allow(dead_code, unused_imports)]
mod db;

fn main() -> cosmic::iced::Result {
    // Starts the applet's event loop with `()` as the application's flags.
    cosmic::applet::run::<app::AppModel>(())
}
