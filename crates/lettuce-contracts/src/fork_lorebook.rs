//! Fork-only: lorebook change history, chat overlays and revert.

use serde::{Deserialize, Serialize};

use crate::{LorebookEntryMutationInput, LorebookEntryView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ForkLorebookChangeScope {
    /// The shared book.
    Global,
    /// Only one chat (overlay).
    Chat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ForkLorebookChangeKind {
    Add,
    Edit,
    Delete,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ForkLorebookChangeOrigin {
    /// Library editor, import into an existing book, AI projects.
    Library,
    /// The chat lorebook sheet's review of drafted updates.
    ChatReview,
    /// A manual edit in the chat lorebook sheet.
    ChatEditor,
    Revert,
    Promote,
}

/// One recorded change of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookChangeView {
    pub id: String,
    pub lorebook_id: String,
    pub entry_id: String,
    pub scope: ForkLorebookChangeScope,
    pub kind: ForkLorebookChangeKind,
    pub origin: ForkLorebookChangeOrigin,
    pub conversation_id: Option<String>,
    pub branch_id: String,
    pub anchor_message_id: String,
    pub job_id: String,
    pub reverts_change_id: String,
    /// The entry before the change; none for an add.
    pub before: Option<LorebookEntryView>,
    /// The entry after the change; none for a delete or reset.
    pub after: Option<LorebookEntryView>,
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub promoted_at: Option<i64>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookHistoryRequest {
    pub lorebook_id: String,
    /// One entry, or the whole book.
    pub entry_id: Option<String>,
}

/// Newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookHistoryView {
    pub changes: Vec<ForkLorebookChangeView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ForkLorebookApplyOrigin {
    ChatReview,
    ChatEditor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookApplyChange {
    pub mutation: LorebookEntryMutationInput,
    /// The draft job that proposed it.
    pub job_id: Option<String>,
}

/// Entry writes made from a chat, recorded with where they came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookApplyRequest {
    pub client_operation_id: String,
    pub lorebook_id: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub expected_revision: u64,
    pub scope: ForkLorebookChangeScope,
    pub origin: ForkLorebookApplyOrigin,
    pub conversation_id: String,
    /// Newest source message of the draft; the chat's head when none.
    pub anchor_message_id: Option<String>,
    pub changes: Vec<ForkLorebookApplyChange>,
}

/// Restores what one change replaced. `force` applies it even when the
/// entry changed again since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookRevertRequest {
    pub client_operation_id: String,
    pub change_id: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub expected_revision: u64,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookChatViewRequest {
    pub conversation_id: String,
    pub lorebook_id: String,
}

/// A book as one chat sees it on its active branch: the shared book with the
/// chat's own changes on top.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookChatBookView {
    pub book: crate::LorebookView,
    /// Shared entries this chat changed.
    pub changed: Vec<String>,
    /// Entries only this chat has.
    pub added: Vec<String>,
    /// Shared entries this chat hides, as they are in the shared book.
    pub deleted: Vec<LorebookEntryView>,
}

/// Drops this chat's version of one entry (all of them when `entry_id` is
/// none) from the current message on; earlier branches keep theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookChatResetRequest {
    pub client_operation_id: String,
    pub conversation_id: String,
    pub lorebook_id: String,
    pub entry_id: Option<String>,
}

/// Moves this chat's version of one entry into the shared book: a changed
/// entry overwrites the shared one, a chat-only entry is added, an entry
/// deleted in the chat is deleted from the book. The chat then follows the
/// shared book for that entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookPromoteRequest {
    pub client_operation_id: String,
    pub conversation_id: String,
    pub lorebook_id: String,
    pub entry_id: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub expected_revision: u64,
}
