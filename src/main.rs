// SPDX-License-Identifier: MIT

//! cosmic-time-tracker: a COSMIC panel applet for tracking time on tasks.
//!
//! See TASKS.md for the phased plan and idea.md for the original concept.

mod app;
// Not yet wired into the applet UI — that's Phase 2. Silence
// not-yet-used warnings on the public API surface until then.
#[allow(dead_code, unused_imports)]
mod db;

fn main() -> cosmic::iced::Result {
    // Starts the applet's event loop with `()` as the application's flags.
    cosmic::applet::run::<app::AppModel>(())
}
