use lettuce_context::{
    DetectionPolicy, KeywordMatchMode, LorebookBehaviorVersion, LorebookEntryDraft,
    LorebookEntryInsertionTarget, LorebookEntryMutation, LorebookMetadataDraft,
    LorebookRepository,
};
use lettuce_types::TimestampMillis;

use super::*;

fn open() -> Database {
    Database::open_in_memory().expect("database")
}

fn metadata() -> LorebookMetadataDraft {
    LorebookMetadataDraft {
        name: "World".into(),
        detection_policy: DetectionPolicy::RecentMessageWindow,
        icon_asset_id: None,
        behavior_version: LorebookBehaviorVersion::LegacyV1,
    }
}

fn draft(title: &str, content: &str) -> LorebookEntryDraft {
    LorebookEntryDraft {
        title: title.into(),
        enabled: true,
        always_active: false,
        keywords: vec![title.into()],
        secondary_keywords: Vec::new(),
        secondary_logic: Default::default(),
        case_sensitive: false,
        match_mode: KeywordMatchMode::Literal,
        content: content.into(),
        priority: 0,
    }
}

fn book(database: &Database) -> LorebookDetails {
    LorebookRepository::create(
        database,
        metadata(),
        vec![draft("Аква", "богиня"), draft("Город", "Аксель")],
        TimestampMillis::new(1),
    )
    .expect("book")
}

#[test]
fn a_new_book_has_no_history_and_entry_writes_record_one_row_each() {
    let database = open();
    let created = book(&database);
    let id = created.book.id.to_string();
    assert!(database.fork_lorebook_changes(&id, None).expect("rows").is_empty());
    let aqua = created.entries[0].id;
    let town = created.entries[1].id;
    let changed = database
        .mutate_lorebook_entries(
            created.book.id,
            created.book.revision,
            vec![
                LorebookEntryMutation::Update {
                    entry_id: aqua,
                    draft: draft("Аква", "бесполезная богиня"),
                },
                LorebookEntryMutation::Remove { entry_id: town },
                LorebookEntryMutation::Add {
                    draft: draft("Даркнесс", "крестоносец"),
                    target: LorebookEntryInsertionTarget::Append,
                },
            ],
            TimestampMillis::new(2),
        )
        .expect("mutate");
    let rows = database.fork_lorebook_changes(&id, None).expect("rows");
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.scope == LorebookChangeScope::Global
        && row.origin == LorebookChangeOrigin::Library
        && row.created_at == 2
        && row.conversation_id.is_none()));
    let edit = rows.iter().find(|row| row.kind == LorebookChangeKind::Edit).expect("edit");
    assert_eq!(edit.entry_id, aqua.to_string());
    assert_eq!(edit.before_entry().expect("before").content, "богиня");
    assert_eq!(edit.after_entry().expect("after").content, "бесполезная богиня");
    let delete = rows.iter().find(|row| row.kind == LorebookChangeKind::Delete).expect("delete");
    assert_eq!(delete.before_entry().expect("before").title, "Город");
    assert!(delete.after.is_null());
    let add = rows.iter().find(|row| row.kind == LorebookChangeKind::Add).expect("add");
    assert!(add.before.is_null());
    assert_eq!(add.after_entry().expect("after").title, "Даркнесс");
    assert_eq!(
        database
            .fork_lorebook_changes(&id, Some(&aqua.to_string()))
            .expect("entry")
            .len(),
        1
    );

    // Order-only and no-op writes are bookkeeping, not history.
    let added = changed.details.entries[1].id;
    database
        .mutate_lorebook_entries(
            created.book.id,
            changed.book_revision,
            vec![LorebookEntryMutation::Reorder {
                entry_id: added,
                target_index: 0,
            }],
            TimestampMillis::new(3),
        )
        .expect("reorder");
    assert_eq!(database.fork_lorebook_changes(&id, None).expect("rows").len(), 3);
}

#[test]
fn history_survives_a_backup_round_trip_and_orphans_are_pruned() {
    let database = open();
    let created = book(&database);
    database
        .mutate_lorebook_entries(
            created.book.id,
            created.book.revision,
            vec![LorebookEntryMutation::Update {
                entry_id: created.entries[0].id,
                draft: draft("Аква", "другое"),
            }],
            TimestampMillis::new(2),
        )
        .expect("mutate");
    let (graph, restored) =
        crate::backup::restore_writer::tests::backup_round_trip(&database, |_| {});
    assert_eq!(graph.fork_lorebook.changes.len(), 1);
    let id = created.book.id.to_string();
    assert_eq!(restored.fork_lorebook_changes(&id, None).expect("rows").len(), 1);

    assert_eq!(database.fork_lorebook_changes_prune().expect("prune"), 0);
    database
        .connection()
        .expect("lock")
        .execute("DELETE FROM lorebooks WHERE id = ?1", [&id])
        .expect("delete book");
    assert_eq!(database.fork_lorebook_changes_prune().expect("prune"), 1);
}

#[test]
fn a_backup_without_history_leaves_the_field_out() {
    let database = open();
    let graph = crate::backup::restore_writer::tests::assert_backup_round_trip(&database);
    let json = serde_json::to_value(&graph).expect("graph json");
    assert!(json.get("fork_lorebook").is_none(), "upstream builds can still read it");
}

fn sync_all(from: &Database, to: &Database, at: i64) {
    use lettuce_sync::{IncomingBatchState, IncomingChangeRepository, LocalChangeJournal};
    from.journal_current_state(TimestampMillis::new(at)).expect("scan source");
    to.journal_current_state(TimestampMillis::new(at)).expect("scan target");
    loop {
        let batch = from
            .outbound_changes(
                &to.local_frontier().expect("frontier"),
                lettuce_sync::MAX_OUTBOUND_CHANGES,
                lettuce_sync::MAX_OUTBOUND_PAYLOAD_BYTES,
            )
            .expect("outbound");
        if batch.changes.is_empty() {
            return;
        }
        let id = lettuce_types::OperationId::new();
        to.stage_incoming_batch(
            lettuce_sync::SyncDeviceId::new(),
            id,
            &lettuce_sync::canonical_batch_hash(&batch.changes),
            &batch.changes,
            TimestampMillis::new(at),
        )
        .expect("stage");
        assert_eq!(
            to.apply_incoming_batch(id, TimestampMillis::new(at)).expect("apply").state,
            IncomingBatchState::Committed
        );
    }
}

#[test]
fn history_syncs_to_another_database_without_duplicating_rows() {
    let host = open();
    let client = open();
    let created = book(&host);
    host.mutate_lorebook_entries(
        created.book.id,
        created.book.revision,
        vec![LorebookEntryMutation::Update {
            entry_id: created.entries[1].id,
            draft: draft("Город", "Аксель, город новичков"),
        }],
        TimestampMillis::new(2),
    )
    .expect("mutate");
    sync_all(&host, &client, 3);
    let id = created.book.id.to_string();
    let rows = client.fork_lorebook_changes(&id, None).expect("rows");
    assert_eq!(rows.len(), 1, "applying the synced book itself records nothing");
    assert_eq!(rows[0].after_entry().expect("after").content, "Аксель, город новичков");
    assert_eq!(rows, host.fork_lorebook_changes(&id, None).expect("host rows"));
}
