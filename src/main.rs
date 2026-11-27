// SPDX-License-Identifier: MIT

//! cosmic-time-tracker: a COSMIC panel applet for tracking time on tasks.

mod app;
// `period_bounds` (used only via the higher-level `total_for_task`) and
// `WeekStart::Sunday` aren't wired into the UI yet — that's Phase 6
// (settings). Silence not-yet-used warnings until then.
// #[allow(dead_code, unused_imports)]
mod db;

fn main() -> cosmic::iced::Result {
    // Starts the applet's event loop
    cosmic::applet::run::<app::AppModel>(())
}
