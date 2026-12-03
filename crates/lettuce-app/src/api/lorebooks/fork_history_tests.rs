use lettuce_contracts::{self as dto, ApiErrorCode};

use super::*;
use crate::api::lorebooks::tests::{create, entry};
use crate::api::tests::{Reply, harness, launch};
use crate::api::{lorebook_entries_mutate, lorebook_get};

fn update(entry_id: &str, title: &str, content: &str) -> dto::LorebookEntryMutationInput {
    dto::LorebookEntryMutationInput::Update {
        entry_id: entry_id.into(),
        entry: super::super::tests::entry(title, content, Some(title)),
    }
}

async fn history(harness: &crate::api::tests::Harness, book: &str) -> Vec<dto::ForkLorebookChangeView> {
    fork_lorebook_history(
        &harness.context,
        dto::ForkLorebookHistoryRequest {
            lorebook_id: book.into(),
            entry_id: None,
        },
    )
    .await
    .expect("history")
    .changes
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_writes_carry_their_chat_and_job_and_library_writes_do_not() {
    let harness = harness(Reply::Text("unused"));
    let conversation = launch(&harness, "launch").await;
    let book = create(
        &harness,
        "book",
        "World",
        vec![entry("Аква", "богиня", Some("Аква")), entry("Город", "Аксель", Some("Город"))],
    )
    .await;
    let book_id = book.lorebook.id.clone();
    assert!(history(&harness, &book_id).await.is_empty(), "creating a book is not history");
    let aqua = book.entries[0].id.clone();
    let town = book.entries[1].id.clone();

    let applied = fork_lorebook_apply(
        &harness.context,
        dto::ForkLorebookApplyRequest {
            client_operation_id: "apply".into(),
            lorebook_id: book_id.clone(),
            expected_revision: book.lorebook.revision,
            scope: dto::ForkLorebookChangeScope::Global,
            origin: dto::ForkLorebookApplyOrigin::ChatReview,
            conversation_id: conversation.clone(),
            anchor_message_id: None,
            changes: vec![dto::ForkLorebookApplyChange {
                mutation: update(&aqua, "Аква", "бесполезная богиня"),
                job_id: Some("job-1".into()),
            }],
        },
    )
    .await
    .expect("apply");
    let rows = history(&harness, &book_id).await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.origin, dto::ForkLorebookChangeOrigin::ChatReview);
    assert_eq!(row.scope, dto::ForkLorebookChangeScope::Global);
    assert_eq!(row.kind, dto::ForkLorebookChangeKind::Edit);
    assert_eq!(row.conversation_id.as_deref(), Some(conversation.as_str()));
    assert!(!row.branch_id.is_empty(), "the chat's active branch is recorded");
    assert_eq!(row.job_id, "job-1");
    assert_eq!(row.before.as_ref().map(|e| e.content.as_str()), Some("богиня"));
    assert_eq!(row.after.as_ref().map(|e| e.content.as_str()), Some("бесполезная богиня"));

    lorebook_entries_mutate(
        &harness.context,
        dto::LorebookEntriesMutateRequest {
            client_operation_id: "library".into(),
            lorebook_id: book_id.clone(),
            expected_revision: applied.lorebook.revision,
            mutations: vec![update(&town, "Город", "Аксель, город новичков")],
        },
    )
    .await
    .expect("library edit");
    let rows = history(&harness, &book_id).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].origin, dto::ForkLorebookChangeOrigin::Library, "newest first");
    assert_eq!(rows[0].conversation_id, None);
    assert_eq!(rows[0].job_id, "");
    let entry_only = fork_lorebook_history(
        &harness.context,
        dto::ForkLorebookHistoryRequest {
            lorebook_id: book_id.clone(),
            entry_id: Some(town),
        },
    )
    .await
    .expect("entry history");
    assert_eq!(entry_only.changes.len(), 1);

    let chat_only = fork_lorebook_apply(
        &harness.context,
        dto::ForkLorebookApplyRequest {
            client_operation_id: "chat".into(),
            lorebook_id: book_id,
            expected_revision: applied.lorebook.revision + 1,
            scope: dto::ForkLorebookChangeScope::Chat,
            origin: dto::ForkLorebookApplyOrigin::ChatEditor,
            conversation_id: conversation,
            anchor_message_id: None,
            changes: Vec::new(),
        },
    )
    .await
    .expect_err("not yet");
    assert_eq!(chat_only.code, ApiErrorCode::InvalidInput);
}

#[tokio::test(flavor = "multi_thread")]
async fn revert_restores_edits_deletes_and_adds_and_guards_later_changes() {
    let harness = harness(Reply::Text("unused"));
    let book = create(
        &harness,
        "book",
        "World",
        vec![entry("Аква", "богиня", Some("Аква")), entry("Город", "Аксель", Some("Город"))],
    )
    .await;
    let book_id = book.lorebook.id.clone();
    let aqua = book.entries[0].id.clone();
    let town = book.entries[1].id.clone();
    let mutate = |key: &'static str, revision: u64, mutations| {
        lorebook_entries_mutate(
            &harness.context,
            dto::LorebookEntriesMutateRequest {
                client_operation_id: key.into(),
                lorebook_id: book_id.clone(),
                expected_revision: revision,
                mutations,
            },
        )
    };
    let revert = |key: &'static str, change: String, revision: u64, force: bool| {
        fork_lorebook_revert(
            &harness.context,
            dto::ForkLorebookRevertRequest {
                client_operation_id: key.into(),
                change_id: change,
                expected_revision: revision,
                force,
            },
        )
    };

    // Edit, then edit again: reverting the first one conflicts unless forced.
    let first = mutate("e1", book.lorebook.revision, vec![update(&aqua, "Аква", "v2")])
        .await
        .expect("e1");
    let first_change = history(&harness, &book_id).await[0].id.clone();
    let second = mutate("e2", first.lorebook.revision, vec![update(&aqua, "Аква", "v3")])
        .await
        .expect("e2");
    let error = revert("r1", first_change.clone(), second.lorebook.revision, false)
        .await
        .expect_err("changed since");
    assert_eq!(error.code, ApiErrorCode::Conflict);
    assert_eq!(error.message, CHANGED_SINCE);
    let latest = history(&harness, &book_id).await[0].id.clone();
    let reverted = revert("r2", latest.clone(), second.lorebook.revision, false)
        .await
        .expect("revert latest");
    assert_eq!(
        reverted.entries.iter().find(|e| e.id == aqua).map(|e| e.content.as_str()),
        Some("v2")
    );
    let rows = history(&harness, &book_id).await;
    assert_eq!(rows[0].origin, dto::ForkLorebookChangeOrigin::Revert);
    assert_eq!(rows[0].reverts_change_id, latest);
    let forced = revert("r3", first_change, reverted.lorebook.revision, true)
        .await
        .expect("forced");
    assert_eq!(
        forced.entries.iter().find(|e| e.id == aqua).map(|e| e.content.as_str()),
        Some("богиня")
    );

    // Delete, then revert: the entry comes back at its place.
    let deleted = mutate(
        "d",
        forced.lorebook.revision,
        vec![dto::LorebookEntryMutationInput::Remove {
            entry_id: town.clone(),
        }],
    )
    .await
    .expect("delete");
    assert_eq!(deleted.entries.len(), 1);
    let delete_change = history(&harness, &book_id).await[0].clone();
    assert_eq!(delete_change.kind, dto::ForkLorebookChangeKind::Delete);
    let restored = revert("rd", delete_change.id, deleted.lorebook.revision, false)
        .await
        .expect("undelete");
    assert_eq!(
        restored.entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
        vec!["Аква", "Город"]
    );

    // Revert of an add removes the entry again.
    let add_change = history(&harness, &book_id).await[0].clone();
    assert_eq!(add_change.kind, dto::ForkLorebookChangeKind::Add);
    let removed = revert("ra", add_change.id, restored.lorebook.revision, false)
        .await
        .expect("unadd");
    assert_eq!(removed.entries.len(), 1);
    let current = lorebook_get(
        &harness.context,
        dto::LorebookGetRequest {
            lorebook_id: book_id.clone(),
        },
    )
    .await
    .expect("get");
    assert_eq!(current.lorebook.revision, removed.lorebook.revision);
}
