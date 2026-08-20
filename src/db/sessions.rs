// SPDX-License-Identifier: MIT

use rusqlite::{Connection, OptionalExtension, params};

use super::{Error, Result, now_unix};

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: i64,
    pub task_id: i64,
    pub start: i64,
    /// `None` means the session is still open (currently tracking).
    pub end: Option<i64>,
    pub note: Option<String>,
}

/// True if some *other* session on `task_id` overlaps `[start, end)`.
/// `end = None` is treated as open-ended (extends to infinity), matching
/// how an in-progress session is stored.
fn overlaps(
    conn: &Connection,
    task_id: i64,
    exclude_id: i64,
    start: i64,
    end: Option<i64>,
) -> Result<bool> {
    let end_bound = end.unwrap_or(i64::MAX);
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sessions
         WHERE task_id = :task_id AND id != :exclude_id
           AND start < :end AND (end IS NULL OR end > :start)",
        rusqlite::named_params! {
            ":task_id": task_id,
            ":exclude_id": exclude_id,
            ":start": start,
            ":end": end_bound,
        },
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Starts an open session for `task_id`. Fails with `AlreadyTracking` if
/// the task already has one (enforced by the unique partial index).
pub fn start_tracking(conn: &Connection, task_id: i64) -> Result<i64> {
    let start = now_unix();
    match conn.execute(
        "INSERT INTO sessions (task_id, start, end, note) VALUES (?1, ?2, NULL, NULL)",
        params![task_id, start],
    ) {
        Ok(_) => Ok(conn.last_insert_rowid()),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            Err(Error::AlreadyTracking(task_id))
        }
        Err(e) => Err(e.into()),
    }
}

/// Closes `task_id`'s open session (if any) by setting `end = now`.
pub fn stop_tracking(conn: &Connection, task_id: i64) -> Result<()> {
    let end = now_unix();
    let updated = conn.execute(
        "UPDATE sessions SET end = ?2 WHERE task_id = ?1 AND end IS NULL",
        params![task_id, end],
    )?;
    if updated == 0 {
        return Err(Error::NotTracking(task_id));
    }
    Ok(())
}

/// Edits a session's start/end/note, rejecting the change (in the same
/// transaction as the check) if it would overlap another session of the
/// same task.
pub fn edit_session(
    conn: &mut Connection,
    session_id: i64,
    start: i64,
    end: Option<i64>,
    note: Option<&str>,
) -> Result<()> {
    let tx = conn.transaction()?;
    let task_id: i64 = tx.query_row(
        "SELECT task_id FROM sessions WHERE id = ?1",
        params![session_id],
        |row| row.get(0),
    )?;
    if overlaps(&tx, task_id, session_id, start, end)? {
        return Err(Error::Overlap);
    }
    tx.execute(
        "UPDATE sessions SET start = ?2, end = ?3, note = ?4 WHERE id = ?1",
        params![session_id, start, end, note],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn delete_session(conn: &Connection, session_id: i64) -> Result<()> {
    conn.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
    Ok(())
}

/// Adds a session by hand (e.g. backfilling forgotten time), subject to
/// the same overlap check as `edit_session`.
pub fn add_manual_session(
    conn: &mut Connection,
    task_id: i64,
    start: i64,
    end: Option<i64>,
    note: Option<&str>,
) -> Result<i64> {
    let tx = conn.transaction()?;
    // No existing row to exclude — -1 never matches a real id.
    if overlaps(&tx, task_id, -1, start, end)? {
        return Err(Error::Overlap);
    }
    tx.execute(
        "INSERT INTO sessions (task_id, start, end, note) VALUES (?1, ?2, ?3, ?4)",
        params![task_id, start, end, note],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// The start time of `task_id`'s open session, if it has one. Cheaper than
/// pulling the whole session list when the UI only needs to know "is this
/// task currently tracking, and since when".
pub fn open_session_start(conn: &Connection, task_id: i64) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT start FROM sessions WHERE task_id = ?1 AND end IS NULL",
        params![task_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(Into::into)
}

pub fn list_sessions_for_task(conn: &Connection, task_id: i64) -> Result<Vec<Session>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, start, end, note FROM sessions \
         WHERE task_id = ?1 ORDER BY start DESC",
    )?;
    let rows = stmt.query_map(params![task_id], |row| {
        Ok(Session {
            id: row.get(0)?,
            task_id: row.get(1)?,
            start: row.get(2)?,
            end: row.get(3)?,
            note: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{create_task, open_in_memory};

    #[test]
    fn start_stop_roundtrip() {
        let conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();

        let session_id = start_tracking(&conn, task_id).unwrap();
        let sessions = list_sessions_for_task(&conn, task_id).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, session_id);
        assert!(sessions[0].end.is_none());

        stop_tracking(&conn, task_id).unwrap();
        let sessions = list_sessions_for_task(&conn, task_id).unwrap();
        assert!(sessions[0].end.is_some());

        // Nothing open anymore.
        assert!(matches!(
            stop_tracking(&conn, task_id),
            Err(Error::NotTracking(id)) if id == task_id
        ));
    }

    #[test]
    fn open_session_start_reflects_tracking_state() {
        let conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        assert_eq!(open_session_start(&conn, task_id).unwrap(), None);

        start_tracking(&conn, task_id).unwrap();
        assert!(open_session_start(&conn, task_id).unwrap().is_some());

        stop_tracking(&conn, task_id).unwrap();
        assert_eq!(open_session_start(&conn, task_id).unwrap(), None);
    }

    #[test]
    fn double_start_rejected() {
        let conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        start_tracking(&conn, task_id).unwrap();
        assert!(matches!(
            start_tracking(&conn, task_id),
            Err(Error::AlreadyTracking(id)) if id == task_id
        ));
    }

    #[test]
    fn simultaneous_tracking_across_tasks_allowed() {
        let conn = open_in_memory().unwrap();
        let a = create_task(&conn, "A", "day").unwrap();
        let b = create_task(&conn, "B", "day").unwrap();
        assert!(start_tracking(&conn, a).is_ok());
        assert!(start_tracking(&conn, b).is_ok());
    }

    #[test]
    fn manual_session_overlap_same_task_rejected() {
        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        add_manual_session(&mut conn, task_id, 1000, Some(2000), None).unwrap();
        // Overlaps [1000, 2000).
        let result = add_manual_session(&mut conn, task_id, 1500, Some(2500), None);
        assert!(matches!(result, Err(Error::Overlap)));
        // Adjacent, non-overlapping (touches at the boundary) is fine.
        assert!(add_manual_session(&mut conn, task_id, 2000, Some(3000), None).is_ok());
    }

    #[test]
    fn manual_session_overlap_different_task_allowed() {
        let mut conn = open_in_memory().unwrap();
        let a = create_task(&conn, "A", "day").unwrap();
        let b = create_task(&conn, "B", "day").unwrap();
        add_manual_session(&mut conn, a, 1000, Some(2000), None).unwrap();
        assert!(add_manual_session(&mut conn, b, 1000, Some(2000), None).is_ok());
    }

    #[test]
    fn edit_session_overlap_rejected_but_self_ignored() {
        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        let s1 = add_manual_session(&mut conn, task_id, 1000, Some(2000), None).unwrap();
        add_manual_session(&mut conn, task_id, 3000, Some(4000), None).unwrap();

        // Editing s1 to overlap the other session should fail.
        assert!(matches!(
            edit_session(&mut conn, s1, 1000, Some(3500), None),
            Err(Error::Overlap)
        ));

        // Editing s1 to a new, non-overlapping range (and not colliding
        // with itself) should succeed.
        edit_session(&mut conn, s1, 1100, Some(1900), None).unwrap();
        let sessions = list_sessions_for_task(&conn, task_id).unwrap();
        let edited = sessions.iter().find(|s| s.id == s1).unwrap();
        assert_eq!(edited.start, 1100);
        assert_eq!(edited.end, Some(1900));
    }

    #[test]
    fn open_session_overlap_with_manual_backfill_rejected() {
        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        let now = now_unix();
        start_tracking(&conn, task_id).unwrap(); // open session starting ~now

        // A manual session that starts before `now` and has no end also
        // overlaps the open session — should be rejected by the unique
        // index / overlap check either way.
        let result = add_manual_session(&mut conn, task_id, now - 100, None, None);
        assert!(result.is_err());
    }

    #[test]
    fn delete_session_removes_row() {
        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        let s1 = add_manual_session(&mut conn, task_id, 1000, Some(2000), None).unwrap();
        delete_session(&conn, s1).unwrap();
        assert!(list_sessions_for_task(&conn, task_id).unwrap().is_empty());
    }
}
