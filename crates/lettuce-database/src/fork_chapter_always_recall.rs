//! Fork-only storage for per-chapter/arc "always recall" pins (migration 9008).

use rusqlite::{OptionalExtension, params};

use crate::{Database, DatabaseError};

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

const PIN_COLUMNS: &[&str] = &["unit_id", "conversation_id", "created_at"];

impl Database {
    pub fn fork_chapter_always_recall_list(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<String>, DatabaseError> {
        let connection = self.connection()?;
        let mut statement = connection.prepare(
            "SELECT unit_id FROM fork_chapter_always_recall
              WHERE conversation_id = ?1
              ORDER BY created_at ASC, unit_id ASC",
        )?;
        let ids = statement
            .query_map(params![conversation_id], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(ids)
    }

    pub fn fork_chapter_always_recall_set(
        &self,
        conversation_id: &str,
        unit_id: &str,
        always_recall: bool,
    ) -> Result<Vec<String>, DatabaseError> {
        let connection = self.connection()?;
        if always_recall {
            connection.execute(
                "INSERT INTO fork_chapter_always_recall (unit_id, conversation_id, created_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT (unit_id) DO UPDATE SET
                    conversation_id = excluded.conversation_id",
                params![unit_id, conversation_id, now_millis()],
            )?;
        } else {
            connection.execute(
                "DELETE FROM fork_chapter_always_recall WHERE unit_id = ?1 AND conversation_id = ?2",
                params![unit_id, conversation_id],
            )?;
        }
        drop(connection);
        self.fork_chapter_always_recall_list(conversation_id)
    }

    pub fn fork_chapter_always_recall_is_pinned(
        &self,
        unit_id: &str,
    ) -> Result<bool, DatabaseError> {
        let connection = self.connection()?;
        let found = connection
            .query_row(
                "SELECT 1 FROM fork_chapter_always_recall WHERE unit_id = ?1",
                params![unit_id],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }
}

pub(crate) fn read_pins_in(
    transaction: &rusqlite::Transaction<'_>,
) -> rusqlite::Result<Vec<lettuce_transfer::BackupSqlRow>> {
    use crate::legacy::legacy_import_backup_adapter::read_rows;
    read_rows(
        transaction,
        "fork_chapter_always_recall",
        PIN_COLUMNS,
        None,
    )
}

pub(crate) fn insert_pins_in(
    transaction: &rusqlite::Transaction<'_>,
    rows: &[lettuce_transfer::BackupSqlRow],
) -> rusqlite::Result<()> {
    use crate::legacy::legacy_import_backup_adapter::insert_rows;
    insert_rows(
        transaction,
        "fork_chapter_always_recall",
        PIN_COLUMNS,
        rows,
    )
}

#[cfg(test)]
mod tests {
    use crate::Database;

    #[test]
    fn pins_round_trip_and_can_be_cleared() {
        let database = Database::open_in_memory().expect("db");
        assert!(
            database
                .fork_chapter_always_recall_list("conv-1")
                .expect("list")
                .is_empty()
        );
        let ids = database
            .fork_chapter_always_recall_set("conv-1", "unit-a", true)
            .expect("pin");
        assert_eq!(ids, vec!["unit-a".to_string()]);
        database
            .fork_chapter_always_recall_set("conv-1", "unit-b", true)
            .expect("pin b");
        let ids = database
            .fork_chapter_always_recall_list("conv-1")
            .expect("list");
        assert_eq!(ids.len(), 2);
        let ids = database
            .fork_chapter_always_recall_set("conv-1", "unit-a", false)
            .expect("unpin");
        assert_eq!(ids, vec!["unit-b".to_string()]);
        assert!(!database
            .fork_chapter_always_recall_is_pinned("unit-a")
            .expect("check"));
        assert!(database
            .fork_chapter_always_recall_is_pinned("unit-b")
            .expect("check"));
    }
}
