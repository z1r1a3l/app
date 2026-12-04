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
            expected_revision: applied.book.lorebook.revision,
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

async fn chat_view(
    harness: &crate::api::tests::Harness,
    chat: &str,
    book: &str,
) -> dto::ForkLorebookChatBookView {
    fork_lorebook_chat_view(
        &harness.context,
        dto::ForkLorebookChatViewRequest {
            conversation_id: chat.into(),
            lorebook_id: book.into(),
        },
    )
    .await
    .expect("chat view")
}

fn content<'a>(view: &'a dto::ForkLorebookChatBookView, id: &str) -> Option<&'a str> {
    view.book.entries.iter().find(|e| e.id == id).map(|e| e.content.as_str())
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_only_changes_follow_the_branch_the_variant_and_stay_out_of_other_chats() {
    use crate::api::conversations::turns_tests::{open, regenerate_request, replied_chat, run_generation};
    use crate::api::tests::RecordingStream;
    use crate::api::{
        conversation_add_user_message, conversation_branch_fork, conversation_branch_select,
        conversation_regenerate,
    };
    use std::sync::Arc;

    let harness = harness(Reply::Text("A reply"));
    let (chat, reply) = replied_chat(&harness, "overlay").await;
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
    let apply = |key: &'static str, anchor: Option<String>, changes: Vec<dto::LorebookEntryMutationInput>| {
        fork_lorebook_apply(
            &harness.context,
            dto::ForkLorebookApplyRequest {
                client_operation_id: key.into(),
                lorebook_id: book_id.clone(),
                expected_revision: book.lorebook.revision,
                scope: dto::ForkLorebookChangeScope::Chat,
                origin: dto::ForkLorebookApplyOrigin::ChatEditor,
                conversation_id: chat.clone(),
                anchor_message_id: anchor,
                changes: changes
                    .into_iter()
                    .map(|mutation| dto::ForkLorebookApplyChange { mutation, job_id: None })
                    .collect(),
            },
        )
    };

    // A chat-only edit anchored at the reply: the chat sees it, the book does not change.
    let applied = apply("a1", Some(reply.clone()), vec![update(&aqua, "Аква", "богиня воды")])
        .await
        .expect("chat apply");
    assert_eq!(content(&applied, &aqua), Some("богиня воды"));
    assert_eq!(applied.changed, vec![aqua.clone()]);
    assert_eq!(applied.book.lorebook.revision, book.lorebook.revision, "the shared book is untouched");
    let shared = lorebook_get(&harness.context, dto::LorebookGetRequest { lorebook_id: book_id.clone() })
        .await
        .expect("get");
    assert_eq!(shared.entries[0].content, "богиня");
    let rows = history(&harness, &book_id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].scope, dto::ForkLorebookChangeScope::Chat);

    // A stale revision is refused, an added entry is the chat's own.
    let stale = fork_lorebook_apply(
        &harness.context,
        dto::ForkLorebookApplyRequest {
            client_operation_id: "stale".into(),
            lorebook_id: book_id.clone(),
            expected_revision: book.lorebook.revision + 5,
            scope: dto::ForkLorebookChangeScope::Chat,
            origin: dto::ForkLorebookApplyOrigin::ChatEditor,
            conversation_id: chat.clone(),
            anchor_message_id: None,
            changes: Vec::new(),
        },
    )
    .await
    .expect_err("stale");
    assert_eq!(stale.code, ApiErrorCode::Conflict);

    // A new chat with the same book starts from the shared book.
    let other = launch(&harness, "other").await;
    let fresh = chat_view(&harness, &other, &book_id).await;
    assert_eq!(content(&fresh, &aqua), Some("богиня"));
    assert!(fresh.changed.is_empty());

    // Regenerating the anchor reply shows another variant: the edit belongs to the old one.
    conversation_regenerate(
        &harness.context,
        regenerate_request(&harness, &chat, &reply, "regen"),
        Arc::new(RecordingStream::default()),
    )
    .await
    .expect("regenerate");
    run_generation(&harness).await;
    let regenerated = chat_view(&harness, &chat, &book_id).await;
    assert_eq!(content(&regenerated, &aqua), Some("богиня"), "hidden on the new variant");

    // A later message carries a chat-only delete; a branch forked at the reply does not see it.
    let current = open(&harness, &chat).await;
    conversation_add_user_message(
        &harness.context,
        dto::ConversationAddUserMessageRequest {
            conversation_id: chat.clone(),
            text: "Later".into(),
            expected_revision: current.revision,
            client_operation_id: "later".into(),
        },
    )
    .await
    .expect("later message");
    let removed = apply(
        "a2",
        None,
        vec![dto::LorebookEntryMutationInput::Remove { entry_id: town.clone() }],
    )
    .await
    .expect("chat delete");
    assert!(removed.book.entries.iter().all(|e| e.id != town));
    assert_eq!(removed.deleted.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec![town.as_str()]);
    let main_branch = open(&harness, &chat).await;
    let main_branch_id = main_branch.branch.branch_id.clone();
    let fork = conversation_branch_fork(
        &harness.context,
        dto::ConversationBranchForkRequest {
            conversation_id: chat.clone(),
            message_id: reply.clone(),
            expected_revision: main_branch.revision,
            client_operation_id: "fork".into(),
        },
    )
    .await
    .expect("fork");
    let forked = chat_view(&harness, &chat, &book_id).await;
    assert_eq!(content(&forked, &town), Some("Аксель"), "the branch from before the delete keeps the entry");
    conversation_branch_select(
        &harness.context,
        dto::ConversationBranchMutationRequest {
            branch_id: main_branch_id,
            expected_revision: fork.revision,
            client_operation_id: "back".into(),
        },
    )
    .await
    .expect("select");
    let back = chat_view(&harness, &chat, &book_id).await;
    assert!(back.book.entries.iter().all(|e| e.id != town), "returning shows that branch's version");

    // Reset brings the shared entry back from here on.
    let reset = fork_lorebook_chat_reset(
        &harness.context,
        dto::ForkLorebookChatResetRequest {
            client_operation_id: "reset".into(),
            conversation_id: chat.clone(),
            lorebook_id: book_id.clone(),
            entry_id: Some(town.clone()),
        },
    )
    .await
    .expect("reset");
    assert_eq!(content(&reset, &town), Some("Аксель"));
    assert!(reset.deleted.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_only_keywords_and_entries_drive_this_chats_activation_only() {
    use crate::api::conversations::turns_tests::replied_chat;
    use crate::api::lorebook_trigger_preview;
    use crate::api::lorebooks::tests::bind_character;

    let harness = harness(Reply::Text("A reply"));
    let book = create(&harness, "book", "World", vec![entry("Dragon", "Dragons fly.", Some("dragon"))]).await;
    bind_character(&harness, harness.character_id, &book.lorebook.id);
    let book = lorebook_get(&harness.context, dto::LorebookGetRequest { lorebook_id: book.lorebook.id.clone() })
        .await
        .expect("get");
    let dragon = book.entries[0].id.clone();
    let (chat, _) = replied_chat(&harness, "keywords").await;
    let mut wyvern = entry("Dragon", "Wyverns fly.", Some("wyvern"));
    wyvern.title = "Dragon".into();
    fork_lorebook_apply(
        &harness.context,
        dto::ForkLorebookApplyRequest {
            client_operation_id: "kw".into(),
            lorebook_id: book.lorebook.id.clone(),
            expected_revision: book.lorebook.revision,
            scope: dto::ForkLorebookChangeScope::Chat,
            origin: dto::ForkLorebookApplyOrigin::ChatEditor,
            conversation_id: chat.clone(),
            anchor_message_id: None,
            changes: vec![
                dto::ForkLorebookApplyChange {
                    mutation: dto::LorebookEntryMutationInput::Update { entry_id: dragon.clone(), entry: wyvern },
                    job_id: None,
                },
                dto::ForkLorebookApplyChange {
                    mutation: dto::LorebookEntryMutationInput::Add {
                        entry: entry("Moon", "The moon is red.", Some("moon")),
                        index: None,
                    },
                    job_id: None,
                },
            ],
        },
    )
    .await
    .expect("chat apply");
    let context = &harness.context;
    let preview = |chat: String, text: &'static str| async move {
        let shown = lorebook_trigger_preview(
            context,
            dto::LorebookTriggerPreviewRequest::Conversation {
                conversation_id: chat,
                composer_text: Some(text.into()),
                speaker_character_id: None,
            },
        )
        .await
        .expect("preview");
        shown.entries.iter().map(|entry| entry.title.clone()).collect::<Vec<_>>()
    };
    assert!(preview(chat.clone(), "A dragon lands").await.is_empty(), "the old keyword no longer fires here");
    assert_eq!(preview(chat.clone(), "A wyvern under the moon").await, vec!["Dragon", "Moon"]);
    let other = launch(&harness, "other").await;
    assert_eq!(preview(other.clone(), "A dragon lands").await, vec!["Dragon"]);
    assert!(preview(other, "A wyvern under the moon").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn promote_moves_a_chat_version_into_the_book_and_copies_carry_chat_changes() {
    use crate::api::conversation_duplicate;
    use crate::api::conversations::turns_tests::replied_chat;

    let harness = harness(Reply::Text("A reply"));
    let (chat, reply) = replied_chat(&harness, "promote").await;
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
    let applied = fork_lorebook_apply(
        &harness.context,
        dto::ForkLorebookApplyRequest {
            client_operation_id: "chat".into(),
            lorebook_id: book_id.clone(),
            expected_revision: book.lorebook.revision,
            scope: dto::ForkLorebookChangeScope::Chat,
            origin: dto::ForkLorebookApplyOrigin::ChatEditor,
            conversation_id: chat.clone(),
            anchor_message_id: Some(reply),
            changes: vec![
                dto::ForkLorebookApplyChange { mutation: update(&aqua, "Аква", "богиня воды"), job_id: None },
                dto::ForkLorebookApplyChange {
                    mutation: dto::LorebookEntryMutationInput::Add { entry: entry("Луна", "красная", Some("луна")), index: None },
                    job_id: None,
                },
            ],
        },
    )
    .await
    .expect("chat apply");
    let moon = applied.added[0].clone();

    // A duplicate with messages keeps the chat's version; the shared book does not.
    let copy = conversation_duplicate(
        &harness.context,
        dto::ConversationDuplicateRequest {
            conversation_id: chat.clone(),
            with_messages: true,
            title: None,
            client_operation_id: "dup".into(),
        },
    )
    .await
    .expect("duplicate");
    let copied = chat_view(&harness, &copy.conversation_id, &book_id).await;
    assert_eq!(content(&copied, &aqua), Some("богиня воды"));
    assert_eq!(copied.added.len(), 1);
    let empty = conversation_duplicate(
        &harness.context,
        dto::ConversationDuplicateRequest {
            conversation_id: chat.clone(),
            with_messages: false,
            title: None,
            client_operation_id: "dup-empty".into(),
        },
    )
    .await
    .expect("duplicate without messages");
    assert!(chat_view(&harness, &empty.conversation_id, &book_id).await.changed.is_empty());

    let promote = |key: &'static str, entry_id: String, revision: u64| {
        fork_lorebook_promote(
            &harness.context,
            dto::ForkLorebookPromoteRequest {
                client_operation_id: key.into(),
                conversation_id: chat.clone(),
                lorebook_id: book_id.clone(),
                entry_id,
                expected_revision: revision,
            },
        )
    };
    let unchanged = promote("p0", town, book.lorebook.revision).await.expect_err("nothing to promote");
    assert_eq!(unchanged.code, ApiErrorCode::InvalidInput);
    let promoted = promote("p1", aqua.clone(), book.lorebook.revision).await.expect("promote edit");
    assert!(promoted.changed.is_empty(), "the chat follows the book again");
    assert_eq!(content(&promoted, &aqua), Some("богиня воды"));
    let shared = lorebook_get(&harness.context, dto::LorebookGetRequest { lorebook_id: book_id.clone() })
        .await
        .expect("get");
    assert_eq!(shared.entries[0].content, "богиня воды");
    let rows = history(&harness, &book_id).await;
    assert_eq!(rows[0].origin, dto::ForkLorebookChangeOrigin::Promote);
    assert_eq!(rows[0].scope, dto::ForkLorebookChangeScope::Global);
    assert!(rows.iter().any(|row| row.scope == dto::ForkLorebookChangeScope::Chat && row.promoted_at.is_some()));

    let promoted = promote("p2", moon, promoted.book.lorebook.revision).await.expect("promote add");
    assert!(promoted.added.is_empty());
    assert_eq!(promoted.book.entries.iter().filter(|e| e.title == "Луна").count(), 1, "shown once, from the book");
    let shared = lorebook_get(&harness.context, dto::LorebookGetRequest { lorebook_id: book_id.clone() })
        .await
        .expect("get");
    assert_eq!(shared.entries.len(), 3);
    // The copy keeps its own rows: promoting in one chat does not touch another.
    assert_eq!(chat_view(&harness, &copy.conversation_id, &book_id).await.added.len(), 1);
}
