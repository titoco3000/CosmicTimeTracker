// SPDX-License-Identifier: MIT

//! SQLite-backed data layer. See `TASKS.md` for the schema and the
//! design decisions behind it (sessions-not-counters, derived totals,
//! per-task overlap enforcement).

mod sessions;
mod settings;
mod tasks;
mod totals;

pub use sessions::{Session, add_manual_session, delete_session, edit_session,
                    list_sessions_for_task, open_session_start, start_tracking, stop_tracking};
pub use settings::{get_week_start, set_week_start};
pub use tasks::{Task, archive_task, create_task, edit_task, list_tasks};
pub use totals::{Period, WeekStart, period_bounds, total_for_task};

use rusqlite::Connection;
use std::path::PathBuf;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tasks (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    main_metric  TEXT NOT NULL DEFAULT 'day',
    archived     INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id       INTEGER PRIMARY KEY,
    task_id  INTEGER NOT NULL REFERENCES tasks(id),
    start    INTEGER NOT NULL,
    end      INTEGER,
    note     TEXT
);
CREATE INDEX IF NOT EXISTS idx_sessions_task_start ON sessions(task_id, start);

CREATE UNIQUE INDEX IF NOT EXISTS idx_one_open_session_per_task
    ON sessions(task_id) WHERE end IS NULL;

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not determine XDG data directory")]
    NoDataDir,
    #[error("session overlaps an existing session for this task")]
    Overlap,
    #[error("task {0} already has an open (tracking) session")]
    AlreadyTracking(i64),
    #[error("task {0} has no open (tracking) session")]
    NotTracking(i64),
}

pub type Result<T> = std::result::Result<T, Error>;

/// `~/.local/share/cosmic-time-tracker` (or `$XDG_DATA_HOME` equivalent).
pub fn data_dir() -> Result<PathBuf> {
    dirs::data_dir()
        .map(|d| d.join("cosmic-time-tracker"))
        .ok_or(Error::NoDataDir)
}

/// Opens (creating if necessary) the on-disk database at `data_dir()`,
/// enables WAL mode, and runs schema migrations.
pub fn open() -> Result<Connection> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let conn = Connection::open(dir.join("data.db"))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&conn)?;
    Ok(conn)
}

/// In-memory database for tests — same schema, no filesystem I/O.
#[cfg(test)]
pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

/// Current unix time in whole seconds.
pub(crate) fn now_unix() -> i64 {
    jiff::Timestamp::now().as_second()
}
