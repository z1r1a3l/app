//! Fork-only: lorebook change history, chat-attributed entry writes and
//! revert. Every entry write is recorded by the database hook
//! (`fork_lorebook_changes.rs`); these commands read it, tag writes made from
//! a chat with where they came from, and undo one change.

use std::collections::HashMap;

use lettuce_context::{
    LorebookEntry, LorebookEntryDraft, LorebookEntryInsertionTarget, LorebookEntryMutation,
};
use lettuce_contracts::{self as dto, ApiError, ApiErrorCode};
use lettuce_database::{
    ForkLorebookChangeKind, ForkLorebookChangeOrigin, ForkLorebookChangeProvenance,
    ForkLorebookChangeRow, ForkLorebookChangeScope, fork_lorebook_authored_eq,
};
use lettuce_types::{LorebookEntryId, LorebookId};

use super::{Failure, entry_view, mutation, revision, view};
use crate::api::ApiContext;
use crate::api::error::{IntoApiError, api_error, invalid_field, parse_id};

/// The message of the conflict a revert returns when the entry changed
/// again after the change; the UI then offers to revert anyway.
pub const CHANGED_SINCE: &str = "lorebook_entry_changed_since";

fn storage(error: impl std::fmt::Display) -> ApiError {
    api_error(ApiErrorCode::Internal, error.to_string())
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure(storage(error))
}

const fn scope_dto(scope: ForkLorebookChangeScope) -> dto::ForkLorebookChangeScope {
    match scope {
        ForkLorebookChangeScope::Global => dto::ForkLorebookChangeScope::Global,
        ForkLorebookChangeScope::Chat => dto::ForkLorebookChangeScope::Chat,
    }
}

const fn kind_dto(kind: ForkLorebookChangeKind) -> dto::ForkLorebookChangeKind {
    match kind {
        ForkLorebookChangeKind::Add => dto::ForkLorebookChangeKind::Add,
        ForkLorebookChangeKind::Edit => dto::ForkLorebookChangeKind::Edit,
        ForkLorebookChangeKind::Delete => dto::ForkLorebookChangeKind::Delete,
        ForkLorebookChangeKind::Reset => dto::ForkLorebookChangeKind::Reset,
    }
}

const fn origin_dto(origin: ForkLorebookChangeOrigin) -> dto::ForkLorebookChangeOrigin {
    match origin {
        ForkLorebookChangeOrigin::Library => dto::ForkLorebookChangeOrigin::Library,
        ForkLorebookChangeOrigin::ChatReview => dto::ForkLorebookChangeOrigin::ChatReview,
        ForkLorebookChangeOrigin::ChatEditor => dto::ForkLorebookChangeOrigin::ChatEditor,
        ForkLorebookChangeOrigin::Revert => dto::ForkLorebookChangeOrigin::Revert,
        ForkLorebookChangeOrigin::Promote => dto::ForkLorebookChangeOrigin::Promote,
    }
}

pub(crate) fn change_view(row: &ForkLorebookChangeRow) -> dto::ForkLorebookChangeView {
    dto::ForkLorebookChangeView {
        id: row.id.clone(),
        lorebook_id: row.lorebook_id.clone(),
        entry_id: row.entry_id.clone(),
        scope: scope_dto(row.scope),
        kind: kind_dto(row.kind),
        origin: origin_dto(row.origin),
        conversation_id: row.conversation_id.clone(),
        branch_id: row.branch_id.clone(),
        anchor_message_id: row.anchor_message_id.clone(),
        job_id: row.job_id.clone(),
        reverts_change_id: row.reverts_change_id.clone(),
        before: row.before_entry().as_ref().map(entry_view),
        after: row.after_entry().as_ref().map(entry_view),
        promoted_at: row.promoted_at,
        created_at: row.created_at,
    }
}

fn draft_of(entry: &LorebookEntry) -> LorebookEntryDraft {
    LorebookEntryDraft {
        title: entry.title.clone(),
        enabled: entry.enabled,
        always_active: entry.always_active,
        keywords: entry.keywords.clone(),
        secondary_keywords: entry.secondary_keywords.clone(),
        secondary_logic: entry.secondary_logic,
        case_sensitive: entry.case_sensitive,
        match_mode: entry.match_mode,
        content: entry.content.clone(),
        priority: entry.priority,
    }
}

pub async fn fork_lorebook_history(
    context: &ApiContext,
    request: dto::ForkLorebookHistoryRequest,
) -> Result<dto::ForkLorebookHistoryView, ApiError> {
    let lorebook_id: LorebookId = parse_id(&request.lorebook_id, "lorebook_id")?;
    let entry_id = request
        .entry_id
        .map(|id| parse_id::<LorebookEntryId>(&id, "entry_id").map(|id| id.to_string()))
        .transpose()?;
    context
        .blocking(move |context| {
            let rows = context
                .backend()
                .database()
                .fork_lorebook_changes(&lorebook_id.to_string(), entry_id.as_deref())
                .map_err(storage)?;
            Ok(dto::ForkLorebookHistoryView {
                changes: rows.iter().map(change_view).collect(),
            })
        })
        .await
}

/// Entry writes made from a chat. The whole-lorebook scope writes the shared
/// book and records the chat, its branch, the anchor message and each draft
/// job on the history rows of this write.
pub async fn fork_lorebook_apply(
    context: &ApiContext,
    request: dto::ForkLorebookApplyRequest,
) -> Result<dto::LorebookView, ApiError> {
    let digest = crate::api::jobs::local::digest(&request)?;
    let id: LorebookId = parse_id(&request.lorebook_id, "lorebook_id")?;
    let expected = revision(request.expected_revision, "expected_revision")?;
    if request.scope == dto::ForkLorebookChangeScope::Chat {
        return Err(invalid_field(
            "scope",
            "chat-only lorebook changes are not available yet",
        ));
    }
    let conversation_id = request.conversation_id.trim().to_owned();
    if conversation_id.is_empty() {
        return Err(invalid_field("conversation_id", "conversation_id is required"));
    }
    let mut job_ids = HashMap::new();
    let mut mutations = Vec::with_capacity(request.changes.len());
    for change in request.changes {
        let parsed = mutation(change.mutation)?;
        if let (Some(job), LorebookEntryMutation::Update { entry_id, .. })
        | (Some(job), LorebookEntryMutation::Remove { entry_id }) =
            (change.job_id.filter(|job| !job.trim().is_empty()), &parsed)
        {
            job_ids.insert(entry_id.to_string(), job);
        }
        mutations.push(parsed);
    }
    let origin = match request.origin {
        dto::ForkLorebookApplyOrigin::ChatReview => ForkLorebookChangeOrigin::ChatReview,
        dto::ForkLorebookApplyOrigin::ChatEditor => ForkLorebookChangeOrigin::ChatEditor,
    };
    let anchor_message_id = request.anchor_message_id;
    context
        .blocking(move |context| {
            context
                .backend()
                .database()
                .commit_api_operation(
                    "fork_lorebook_apply",
                    &request.client_operation_id,
                    &digest,
                    context.now(),
                    |scope| {
                        let mark = scope.fork_lorebook_change_mark().map_err(failure)?;
                        let details = scope
                            .mutate_lorebook_entries(id, expected, mutations, context.now())
                            .map_err(|error| Failure(error.into_api_error()))?;
                        let anchor = scope
                            .fork_lorebook_chat_anchor(&conversation_id, anchor_message_id.as_deref())
                            .map_err(failure)?;
                        scope
                            .fork_lorebook_change_tag(
                                &id.to_string(),
                                mark,
                                &ForkLorebookChangeProvenance {
                                    origin: Some(origin),
                                    conversation_id: Some(conversation_id.clone()),
                                    branch_id: anchor.branch_id,
                                    anchor_message_id: anchor.message_id,
                                    anchor_variant: anchor.variant,
                                    job_ids,
                                    reverts_change_id: String::new(),
                                },
                            )
                            .map_err(failure)?;
                        Ok::<_, Failure>(view(context, &details))
                    },
                )
                .map_err(|error| error.0)
        })
        .await
}

/// The write that undoes `row` on `entries`, or why it cannot.
fn revert_mutation(
    row: &ForkLorebookChangeRow,
    entries: &[LorebookEntry],
    force: bool,
) -> Result<LorebookEntryMutation, ApiError> {
    let current = entries
        .iter()
        .find(|entry| entry.id.to_string() == row.entry_id);
    let changed_since = |after: Option<LorebookEntry>, current: &LorebookEntry| {
        !force && after.is_none_or(|after| !fork_lorebook_authored_eq(&after, current))
    };
    let conflict = || api_error(ApiErrorCode::Conflict, CHANGED_SINCE);
    match row.kind {
        ForkLorebookChangeKind::Edit => {
            let before = row
                .before_entry()
                .ok_or_else(|| storage("the change lost its previous entry"))?;
            match current {
                Some(current) => {
                    if changed_since(row.after_entry(), current) {
                        return Err(conflict());
                    }
                    Ok(LorebookEntryMutation::Update {
                        entry_id: current.id,
                        draft: draft_of(&before),
                    })
                }
                // Deleted since: bring the old version back as an entry.
                None => Ok(LorebookEntryMutation::Add {
                    draft: draft_of(&before),
                    target: insertion(before.ordinal, entries.len()),
                }),
            }
        }
        ForkLorebookChangeKind::Add => match current {
            Some(current) => {
                if changed_since(row.after_entry(), current) {
                    return Err(conflict());
                }
                Ok(LorebookEntryMutation::Remove {
                    entry_id: current.id,
                })
            }
            None => Err(invalid_field("change_id", "the added entry is already gone")),
        },
        ForkLorebookChangeKind::Delete => {
            let before = row
                .before_entry()
                .ok_or_else(|| storage("the change lost its deleted entry"))?;
            Ok(LorebookEntryMutation::Add {
                draft: draft_of(&before),
                target: insertion(before.ordinal, entries.len()),
            })
        }
        ForkLorebookChangeKind::Reset => Err(invalid_field(
            "change_id",
            "a reset of a chat overlay is undone in its chat",
        )),
    }
}

fn insertion(ordinal: u32, len: usize) -> LorebookEntryInsertionTarget {
    let at = usize::try_from(ordinal).unwrap_or(usize::MAX);
    if at >= len {
        LorebookEntryInsertionTarget::Append
    } else {
        LorebookEntryInsertionTarget::At(at)
    }
}

/// Restores what one shared-book change replaced. The undo is itself a
/// change (origin `revert`) and can be reverted in turn.
pub async fn fork_lorebook_revert(
    context: &ApiContext,
    request: dto::ForkLorebookRevertRequest,
) -> Result<dto::LorebookView, ApiError> {
    let digest = crate::api::jobs::local::digest(&request)?;
    let expected = revision(request.expected_revision, "expected_revision")?;
    let change_id = request.change_id.trim().to_owned();
    if change_id.is_empty() {
        return Err(invalid_field("change_id", "change_id is required"));
    }
    let force = request.force;
    context
        .blocking(move |context| {
            context
                .backend()
                .database()
                .commit_api_operation(
                    "fork_lorebook_revert",
                    &request.client_operation_id,
                    &digest,
                    context.now(),
                    |scope| {
                        let row = scope
                            .fork_lorebook_change(&change_id)
                            .map_err(failure)?
                            .ok_or_else(|| {
                                Failure(api_error(ApiErrorCode::NotFound, "change not found"))
                            })?;
                        if row.scope != ForkLorebookChangeScope::Global {
                            return Err(Failure(invalid_field(
                                "change_id",
                                "chat-only changes are reverted in their chat",
                            )));
                        }
                        let id: LorebookId = parse_id(&row.lorebook_id, "lorebook_id")
                            .map_err(Failure)?;
                        let book = scope
                            .fork_lorebook_details(id)
                            .map_err(failure)?
                            .ok_or_else(|| {
                                Failure(api_error(ApiErrorCode::NotFound, "lorebook not found"))
                            })?;
                        let undo = revert_mutation(&row, &book.entries, force).map_err(Failure)?;
                        let mark = scope.fork_lorebook_change_mark().map_err(failure)?;
                        let details = scope
                            .mutate_lorebook_entries(id, expected, vec![undo], context.now())
                            .map_err(|error| Failure(error.into_api_error()))?;
                        scope
                            .fork_lorebook_change_tag(
                                &id.to_string(),
                                mark,
                                &ForkLorebookChangeProvenance {
                                    origin: Some(ForkLorebookChangeOrigin::Revert),
                                    conversation_id: row.conversation_id.clone(),
                                    branch_id: row.branch_id.clone(),
                                    anchor_message_id: row.anchor_message_id.clone(),
                                    anchor_variant: row.anchor_variant.clone(),
                                    job_ids: HashMap::new(),
                                    reverts_change_id: row.id.clone(),
                                },
                            )
                            .map_err(failure)?;
                        Ok::<_, Failure>(view(context, &details))
                    },
                )
                .map_err(|error| error.0)
        })
        .await
}

#[cfg(test)]
#[path = "fork_history_tests.rs"]
mod tests;
