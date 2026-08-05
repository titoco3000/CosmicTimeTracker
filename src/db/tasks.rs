// SPDX-License-Identifier: MIT

use rusqlite::{Connection, params};

use super::{Result, now_unix};

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: i64,
    pub name: String,
    pub main_metric: String,
    pub archived: bool,
    pub created_at: i64,
}

pub fn create_task(conn: &Connection, name: &str, main_metric: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO tasks (name, main_metric, archived, created_at) VALUES (?1, ?2, 0, ?3)",
        params![name, main_metric, now_unix()],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Lists tasks ordered by creation time. Archived tasks are excluded
/// unless `include_archived` is set.
pub fn list_tasks(conn: &Connection, include_archived: bool) -> Result<Vec<Task>> {
    let sql = if include_archived {
        "SELECT id, name, main_metric, archived, created_at FROM tasks ORDER BY created_at"
    } else {
        "SELECT id, name, main_metric, archived, created_at FROM tasks \
         WHERE archived = 0 ORDER BY created_at"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |row| {
        Ok(Task {
            id: row.get(0)?,
            name: row.get(1)?,
            main_metric: row.get(2)?,
            archived: row.get::<_, i64>(3)? != 0,
            created_at: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn edit_task(conn: &Connection, id: i64, name: &str, main_metric: &str) -> Result<()> {
    conn.execute(
        "UPDATE tasks SET name = ?2, main_metric = ?3 WHERE id = ?1",
        params![id, name, main_metric],
    )?;
    Ok(())
}

pub fn archive_task(conn: &Connection, id: i64, archived: bool) -> Result<()> {
    conn.execute(
        "UPDATE tasks SET archived = ?2 WHERE id = ?1",
        params![id, archived as i64],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn create_and_list() {
        let conn = open_in_memory().unwrap();
        let id = create_task(&conn, "Deep work", "day").unwrap();
        let tasks = list_tasks(&conn, false).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, id);
        assert_eq!(tasks[0].name, "Deep work");
        assert_eq!(tasks[0].main_metric, "day");
        assert!(!tasks[0].archived);
    }

    #[test]
    fn archived_excluded_by_default() {
        let conn = open_in_memory().unwrap();
        let id = create_task(&conn, "Old task", "week").unwrap();
        archive_task(&conn, id, true).unwrap();
        assert!(list_tasks(&conn, false).unwrap().is_empty());
        assert_eq!(list_tasks(&conn, true).unwrap().len(), 1);
    }

    #[test]
    fn edit_updates_fields() {
        let conn = open_in_memory().unwrap();
        let id = create_task(&conn, "Name", "day").unwrap();
        edit_task(&conn, id, "New name", "month").unwrap();
        let tasks = list_tasks(&conn, false).unwrap();
        assert_eq!(tasks[0].name, "New name");
        assert_eq!(tasks[0].main_metric, "month");
    }
}
