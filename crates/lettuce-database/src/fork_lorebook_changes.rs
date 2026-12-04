//! Fork-only (z1r1a3l/app): lorebook change history and chat overlays
//! (migration 9010).
//!
//! Every write that replaces a book's entries (`replace_lorebook_details`)
//! records one `global` row per added, edited or deleted entry, with the
//! whole previous and new entry. Fork commands that write on behalf of a chat
//! tag the rows of their own operation with the chat, branch, anchor message
//! and job afterwards (`fork_lorebook_change_tag`), inside the same
//! transaction. Rows are never pruned by count; only rows whose lorebook or
//! (chat scope) conversation is gone.

use std::collections::HashMap;

use lettuce_context::{LorebookDetails, LorebookEntry};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::{ApiOperationTransaction, Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LorebookChangeScope {
    Global,
    Chat,
}

impl LorebookChangeScope {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Chat => "chat",
        }
    }

    fn parse(value: &str) -> Self {
        if value == "chat" { Self::Chat } else { Self::Global }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LorebookChangeKind {
    Add,
    Edit,
    Delete,
    Reset,
}

impl LorebookChangeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Edit => "edit",
            Self::Delete => "delete",
            Self::Reset => "reset",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "add" => Self::Add,
            "delete" => Self::Delete,
            "reset" => Self::Reset,
            _ => Self::Edit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LorebookChangeOrigin {
    /// Library editor, imports into an existing book, AI projects: anything
    /// that is not a fork command.
    Library,
    ChatReview,
    ChatEditor,
    Revert,
    Promote,
}

impl LorebookChangeOrigin {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::ChatReview => "chat_review",
            Self::ChatEditor => "chat_editor",
            Self::Revert => "revert",
            Self::Promote => "promote",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "chat_review" => Self::ChatReview,
            "chat_editor" => Self::ChatEditor,
            "revert" => Self::Revert,
            "promote" => Self::Promote,
            _ => Self::Library,
        }
    }
}

/// One stored change.
#[derive(Debug, Clone, PartialEq)]
pub struct LorebookChangeRow {
    pub id: String,
    pub lorebook_id: String,
    pub entry_id: String,
    pub scope: LorebookChangeScope,
    pub kind: LorebookChangeKind,
    pub origin: LorebookChangeOrigin,
    pub conversation_id: Option<String>,
    pub branch_id: String,
    pub anchor_message_id: String,
    pub anchor_variant: String,
    pub job_id: String,
    pub reverts_change_id: String,
    /// The whole entry before the change (`null` for an add).
    pub before: serde_json::Value,
    /// Global rows: the whole entry after the change (`null` for a delete).
    /// Chat rows: the changed fields only.
    pub after: serde_json::Value,
    pub promoted_at: Option<i64>,
    pub created_at: i64,
}

impl LorebookChangeRow {
    #[must_use]
    pub fn before_entry(&self) -> Option<LorebookEntry> {
        serde_json::from_value(self.before.clone()).ok()
    }

    #[must_use]
    pub fn after_entry(&self) -> Option<LorebookEntry> {
        if self.scope == LorebookChangeScope::Chat && self.kind == LorebookChangeKind::Edit {
            // Chat edits keep only the changed fields: lay them over `before`.
            let mut entry = self.before_entry()?;
            serde_json::from_value::<lettuce_context::fork_lorebook::EntryPatch>(self.after.clone())
                .ok()?
                .apply(&mut entry);
            return Some(entry);
        }
        serde_json::from_value(self.after.clone()).ok()
    }
}

/// Who a fork command wrote for; applied to the rows of its own operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LorebookChangeProvenance {
    pub origin: Option<LorebookChangeOrigin>,
    pub conversation_id: Option<String>,
    pub branch_id: String,
    pub anchor_message_id: String,
    pub anchor_variant: String,
    /// Job per entry id; entries without one keep an empty job.
    pub job_ids: HashMap<String, String>,
    pub reverts_change_id: String,
}

/// Whether two versions of an entry differ in what the user authors. Order,
/// revision and timestamps are bookkeeping and never make a history row.
#[must_use]
pub fn authored_eq(a: &LorebookEntry, b: &LorebookEntry) -> bool {
    a.title == b.title
        && a.enabled == b.enabled
        && a.always_active == b.always_active
        && a.keywords == b.keywords
        && a.secondary_keywords == b.secondary_keywords
        && a.secondary_logic == b.secondary_logic
        && a.case_sensitive == b.case_sensitive
        && a.match_mode == b.match_mode
        && a.content == b.content
        && a.priority == b.priority
}

fn to_json(entry: Option<&LorebookEntry>) -> rusqlite::Result<String> {
    serde_json::to_string(&entry)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

/// The hook of `replace_lorebook_details`: one `global` row per entry that
/// was added, edited or deleted between `before` and `after`.
pub(crate) fn record_in(
    tx: &Transaction<'_>,
    before: &LorebookDetails,
    after: &LorebookDetails,
) -> rusqlite::Result<usize> {
    let at = after.book.updated_at.get();
    let lorebook_id = after.book.id.to_string();
    let old: HashMap<_, _> = before.entries.iter().map(|entry| (entry.id, entry)).collect();
    let mut changes: Vec<(LorebookChangeKind, Option<&LorebookEntry>, Option<&LorebookEntry>)> =
        Vec::new();
    for entry in &after.entries {
        match old.get(&entry.id) {
            None => changes.push((LorebookChangeKind::Add, None, Some(entry))),
            Some(previous) if !authored_eq(previous, entry) => {
                changes.push((LorebookChangeKind::Edit, Some(previous), Some(entry)));
            }
            Some(_) => {}
        }
    }
    let kept: std::collections::HashSet<_> = after.entries.iter().map(|entry| entry.id).collect();
    for entry in &before.entries {
        if !kept.contains(&entry.id) {
            changes.push((LorebookChangeKind::Delete, Some(entry), None));
        }
    }
    for (kind, previous, next) in &changes {
        let entry_id = previous.or(*next).map(|entry| entry.id.to_string()).unwrap_or_default();
        tx.execute(
            "INSERT INTO fork_lorebook_changes
             (id, lorebook_id, entry_id, scope, kind, origin, before_json, after_json, created_at)
             VALUES (?1, ?2, ?3, 'global', ?4, 'library', ?5, ?6, ?7)",
            params![
                uuid::Uuid::new_v4().to_string(),
                lorebook_id,
                entry_id,
                kind.as_str(),
                to_json(*previous)?,
                to_json(*next)?,
                at,
            ],
        )?;
    }
    Ok(changes.len())
}

const SELECT: &str = "SELECT id, lorebook_id, entry_id, scope, kind, origin, conversation_id,
        branch_id, anchor_message_id, anchor_variant, job_id, reverts_change_id,
        before_json, after_json, promoted_at, created_at FROM fork_lorebook_changes";

fn row_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<LorebookChangeRow> {
    let json = |index: usize| -> rusqlite::Result<serde_json::Value> {
        let text: String = row.get(index)?;
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(error))
        })
    };
    Ok(LorebookChangeRow {
        id: row.get(0)?,
        lorebook_id: row.get(1)?,
        entry_id: row.get(2)?,
        scope: LorebookChangeScope::parse(&row.get::<_, String>(3)?),
        kind: LorebookChangeKind::parse(&row.get::<_, String>(4)?),
        origin: LorebookChangeOrigin::parse(&row.get::<_, String>(5)?),
        conversation_id: row.get(6)?,
        branch_id: row.get(7)?,
        anchor_message_id: row.get(8)?,
        anchor_variant: row.get(9)?,
        job_id: row.get(10)?,
        reverts_change_id: row.get(11)?,
        before: json(12)?,
        after: json(13)?,
        promoted_at: row.get(14)?,
        created_at: row.get(15)?,
    })
}

pub(crate) fn get_in(
    connection: &rusqlite::Connection,
    id: &str,
) -> rusqlite::Result<Option<LorebookChangeRow>> {
    connection
        .query_row(&format!("{SELECT} WHERE id = ?1"), params![id], row_of)
        .optional()
}

fn list_in(
    connection: &rusqlite::Connection,
    lorebook_id: &str,
    entry_id: Option<&str>,
) -> rusqlite::Result<Vec<LorebookChangeRow>> {
    let mut statement = connection.prepare(&format!(
        "{SELECT} WHERE lorebook_id = ?1 AND (?2 IS NULL OR entry_id = ?2)
         ORDER BY created_at DESC, rowid DESC"
    ))?;
    statement
        .query_map(params![lorebook_id, entry_id], row_of)?
        .collect()
}

impl ApiOperationTransaction<'_, '_> {
    /// The newest local row so far; pass it to `fork_lorebook_change_tag`
    /// after the write.
    pub fn fork_lorebook_change_mark(&self) -> rusqlite::Result<i64> {
        self.transaction.query_row(
            "SELECT COALESCE(MAX(rowid), 0) FROM fork_lorebook_changes",
            [],
            |row| row.get(0),
        )
    }

    /// Tags the `global` rows of `lorebook_id` written after `mark` with
    /// `provenance`; returns their ids, oldest first.
    pub fn fork_lorebook_change_tag(
        &self,
        lorebook_id: &str,
        mark: i64,
        provenance: &LorebookChangeProvenance,
    ) -> rusqlite::Result<Vec<String>> {
        let rows = {
            let mut statement = self.transaction.prepare(
                "SELECT id, entry_id FROM fork_lorebook_changes
                 WHERE rowid > ?1 AND lorebook_id = ?2 AND scope = 'global' ORDER BY rowid",
            )?;
            statement
                .query_map(params![mark, lorebook_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (id, entry_id) in &rows {
            self.transaction.execute(
                "UPDATE fork_lorebook_changes SET origin = ?2, conversation_id = ?3,
                    branch_id = ?4, anchor_message_id = ?5, anchor_variant = ?6, job_id = ?7,
                    reverts_change_id = ?8
                 WHERE id = ?1",
                params![
                    id,
                    provenance.origin.unwrap_or(LorebookChangeOrigin::Library).as_str(),
                    provenance.conversation_id,
                    provenance.branch_id,
                    provenance.anchor_message_id,
                    provenance.anchor_variant,
                    provenance.job_ids.get(entry_id).cloned().unwrap_or_default(),
                    provenance.reverts_change_id,
                ],
            )?;
        }
        Ok(rows.into_iter().map(|(id, _)| id).collect())
    }

    pub fn fork_lorebook_change(&self, id: &str) -> rusqlite::Result<Option<LorebookChangeRow>> {
        get_in(self.transaction, id)
    }

    /// The book as stored now, inside this operation.
    pub fn fork_lorebook_details(
        &self,
        id: lettuce_types::LorebookId,
    ) -> rusqlite::Result<Option<LorebookDetails>> {
        crate::lorebook::lorebook_adapter::load_details(self.transaction, id)
    }

    /// Provenance of a write made from `conversation_id`: its active branch,
    /// the anchor message (`message_id`, else the branch head) and the
    /// variant that message shows. Unknown ids give empty strings.
    pub fn fork_lorebook_chat_anchor(
        &self,
        conversation_id: &str,
        message_id: Option<&str>,
    ) -> rusqlite::Result<ChatAnchor> {
        let branch: Option<(String, Option<String>)> = self
            .transaction
            .query_row(
                "SELECT b.id, b.head_message_id FROM conversations c
                 JOIN conversation_branches b ON b.conversation_id = c.id AND b.id = c.active_branch_id
                 WHERE c.id = ?1",
                params![conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let (branch_id, head) = branch.unwrap_or_default();
        let message_id = message_id
            .filter(|id| !id.trim().is_empty())
            .map(str::to_owned)
            .or(head)
            .unwrap_or_default();
        let variant: Option<(Option<String>, Option<String>)> = if message_id.is_empty() {
            None
        } else {
            self.transaction
                .query_row(
                    "SELECT active_candidate_id, active_revision_id
                     FROM conversation_messages WHERE conversation_id = ?1 AND id = ?2",
                    params![conversation_id, message_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
        };
        let variant = match variant {
            Some((Some(candidate), _)) => format!("c:{candidate}"),
            Some((None, Some(revision))) => format!("r:{revision}"),
            _ => String::new(),
        };
        Ok(ChatAnchor {
            branch_id,
            message_id,
            variant,
        })
    }
}

/// `(message id, shown variant)` of the active branch's shown path, oldest
/// first; tombstoned messages are left out.
pub(crate) fn shown_path_in(
    connection: &rusqlite::Connection,
    conversation_id: &str,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut statement = connection.prepare(
        "WITH RECURSIVE chain(id, parent, depth) AS (
             SELECT m.id, m.parent_message_id, 0 FROM conversations c
               JOIN conversation_branches b ON b.conversation_id = c.id AND b.id = c.active_branch_id
               JOIN conversation_messages m ON m.conversation_id = c.id AND m.id = b.head_message_id
              WHERE c.id = ?1
             UNION ALL
             SELECT m.id, m.parent_message_id, chain.depth + 1 FROM chain
               JOIN conversation_messages m ON m.conversation_id = ?1 AND m.id = chain.parent
         )
         SELECT m.id, m.active_candidate_id, m.active_revision_id, m.visibility
           FROM chain JOIN conversation_messages m ON m.conversation_id = ?1 AND m.id = chain.id
          ORDER BY chain.depth DESC",
    )?;
    let rows = statement
        .query_map(params![conversation_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter(|(_, _, _, visibility)| visibility != "tombstoned")
        .map(|(id, candidate, revision, _)| {
            let variant = match (candidate, revision) {
                (Some(candidate), _) => format!("c:{candidate}"),
                (None, Some(revision)) => format!("r:{revision}"),
                _ => String::new(),
            };
            (id, variant)
        })
        .collect())
}

fn overlay_rows_in(
    connection: &rusqlite::Connection,
    conversation_id: &str,
    lorebook_id: &str,
) -> rusqlite::Result<Vec<lettuce_context::fork_lorebook::OverlayRow>> {
    use lettuce_context::fork_lorebook::{OverlayKind, OverlayRow};
    let mut statement = connection.prepare(
        "SELECT id, entry_id, kind, after_json, anchor_message_id, anchor_variant, created_at
           FROM fork_lorebook_changes
          WHERE scope = 'chat' AND conversation_id = ?1 AND lorebook_id = ?2 AND promoted_at IS NULL
          ORDER BY created_at, rowid",
    )?;
    statement
        .query_map(params![conversation_id, lorebook_id], |row| {
            let after: String = row.get(3)?;
            Ok(OverlayRow {
                id: row.get(0)?,
                entry_id: row.get(1)?,
                kind: match row.get::<_, String>(2)?.as_str() {
                    "add" => OverlayKind::Add,
                    "delete" => OverlayKind::Delete,
                    "reset" => OverlayKind::Reset,
                    _ => OverlayKind::Edit,
                },
                after: serde_json::from_str(&after).unwrap_or(serde_json::Value::Null),
                anchor_message_id: row.get(4)?,
                anchor_variant: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?
        .collect()
}

/// A book as a chat sees it now (its active branch); `None` when the book is gone.
pub(crate) fn overlaid_in(
    connection: &rusqlite::Connection,
    conversation_id: &str,
    lorebook_id: lettuce_types::LorebookId,
) -> rusqlite::Result<Option<lettuce_context::fork_lorebook::Overlaid>> {
    let Some(details) = crate::lorebook::lorebook_adapter::load_details(connection, lorebook_id)? else {
        return Ok(None);
    };
    let rows = overlay_rows_in(connection, conversation_id, &lorebook_id.to_string())?;
    let path = shown_path_in(connection, conversation_id)?;
    Ok(Some(lettuce_context::fork_lorebook::resolve(&details, &rows, &path)))
}

/// Copies `source`'s unpromoted chat rows anchored at copied messages to the
/// copy, re-anchored at the new message ids. Only rows of the variant each
/// message shows at copy time come along (the copy has new variant ids, so
/// the rows are stored with any variant).
pub(crate) fn copy_overlay_in(
    connection: &rusqlite::Connection,
    source: lettuce_types::ConversationId,
    (target, branch): (lettuce_types::ConversationId, lettuce_types::ConversationBranchId),
    message_ids: &HashMap<lettuce_types::MessageId, lettuce_types::MessageId>,
) -> rusqlite::Result<usize> {
    if message_ids.is_empty() {
        return Ok(0);
    }
    let mapped: HashMap<String, String> =
        message_ids.iter().map(|(old, new)| (old.to_string(), new.to_string())).collect();
    let mut statement = connection.prepare(
        "SELECT f.id, f.anchor_message_id, f.anchor_variant, m.active_candidate_id, m.active_revision_id
           FROM fork_lorebook_changes f
           LEFT JOIN conversation_messages m ON m.conversation_id = f.conversation_id AND m.id = f.anchor_message_id
          WHERE f.scope = 'chat' AND f.conversation_id = ?1 AND f.promoted_at IS NULL
          ORDER BY f.created_at, f.rowid",
    )?;
    let rows = statement
        .query_map(params![source.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut copied = 0;
    for (id, anchor, variant, candidate, revision) in rows {
        let Some(new_anchor) = mapped.get(&anchor) else { continue };
        let shown = match (candidate, revision) {
            (Some(candidate), _) => format!("c:{candidate}"),
            (None, Some(revision)) => format!("r:{revision}"),
            _ => String::new(),
        };
        if !variant.is_empty() && variant != shown {
            continue;
        }
        copied += connection.execute(
            "INSERT INTO fork_lorebook_changes
             (id, lorebook_id, entry_id, scope, kind, origin, conversation_id, branch_id,
              anchor_message_id, anchor_variant, job_id, reverts_change_id, before_json, after_json, created_at)
             SELECT ?2, lorebook_id, entry_id, scope, kind, origin, ?3, ?4, ?5, '', job_id, reverts_change_id,
                    before_json, after_json, created_at
               FROM fork_lorebook_changes WHERE id = ?1",
            params![id, uuid::Uuid::new_v4().to_string(), target.to_string(), branch.to_string(), new_anchor],
        )?;
    }
    Ok(copied)
}

/// Why a chat-only write could not be stored.
#[derive(Debug)]
pub enum ChatApplyError {
    NotFound,
    NoAnchor,
    Lorebook(lettuce_context::LorebookRepositoryError),
    Storage(rusqlite::Error),
}

impl From<rusqlite::Error> for ChatApplyError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

impl ApiOperationTransaction<'_, '_> {
    /// Applies `mutations` to the book as this chat sees it and stores the
    /// differences as chat rows anchored at `anchor`. The shared book is not
    /// touched. Returns the book as the chat sees it afterwards.
    pub fn fork_lorebook_chat_apply(
        &self,
        lorebook_id: lettuce_types::LorebookId,
        conversation_id: &str,
        mutations: Vec<lettuce_context::LorebookEntryMutation>,
        provenance: &LorebookChangeProvenance,
        now: lettuce_types::TimestampMillis,
    ) -> Result<lettuce_context::fork_lorebook::Overlaid, ChatApplyError> {
        use lettuce_context::fork_lorebook::EntryPatch;
        if provenance.anchor_message_id.is_empty() {
            return Err(ChatApplyError::NoAnchor);
        }
        let before = overlaid_in(self.transaction, conversation_id, lorebook_id)?
            .ok_or(ChatApplyError::NotFound)?;
        let mut entries = before.details.entries.clone();
        for mutation in mutations {
            crate::lorebook::lorebook_adapter::apply_entry_mutation(lorebook_id, &mut entries, mutation, now)
                .map_err(ChatApplyError::Lorebook)?;
        }
        let old: HashMap<_, _> = before.details.entries.iter().map(|entry| (entry.id, entry)).collect();
        let mut rows: Vec<(LorebookChangeKind, String, String, String)> = Vec::new();
        let json = |value: &dyn erased::Json| value.json();
        for entry in &entries {
            match old.get(&entry.id) {
                None => rows.push((LorebookChangeKind::Add, entry.id.to_string(), "null".into(), json(entry)?)),
                Some(previous) => {
                    let patch = EntryPatch::between(previous, entry);
                    if !patch.is_empty() {
                        rows.push((LorebookChangeKind::Edit, entry.id.to_string(), json(*previous)?, json(&patch)?));
                    }
                }
            }
        }
        let kept: std::collections::HashSet<_> = entries.iter().map(|entry| entry.id).collect();
        for entry in &before.details.entries {
            if !kept.contains(&entry.id) {
                rows.push((LorebookChangeKind::Delete, entry.id.to_string(), json(entry)?, "null".into()));
            }
        }
        // Never older than what the chat already has, so the fold keeps order
        // even when the clock steps back.
        let latest: Option<i64> = self.transaction.query_row(
            "SELECT MAX(created_at) FROM fork_lorebook_changes WHERE scope = 'chat' AND conversation_id = ?1",
            params![conversation_id],
            |row| row.get(0),
        )?;
        let at = latest.map_or(now.get(), |latest| now.get().max(latest + 1));
        for (kind, entry_id, before_json, after_json) in rows {
            self.transaction.execute(
                "INSERT INTO fork_lorebook_changes
                 (id, lorebook_id, entry_id, scope, kind, origin, conversation_id, branch_id,
                  anchor_message_id, anchor_variant, job_id, reverts_change_id, before_json, after_json, created_at)
                 VALUES (?1, ?2, ?3, 'chat', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    lorebook_id.to_string(),
                    entry_id,
                    kind.as_str(),
                    provenance.origin.unwrap_or(LorebookChangeOrigin::ChatEditor).as_str(),
                    conversation_id,
                    provenance.branch_id,
                    provenance.anchor_message_id,
                    provenance.anchor_variant,
                    provenance.job_ids.get(&entry_id).cloned().unwrap_or_default(),
                    provenance.reverts_change_id,
                    before_json,
                    after_json,
                    at,
                ],
            )?;
        }
        Ok(overlaid_in(self.transaction, conversation_id, lorebook_id)?.ok_or(ChatApplyError::NotFound)?)
    }

    /// The book as `conversation_id` sees it inside this operation.
    pub fn fork_lorebook_chat_overlaid(
        &self,
        conversation_id: &str,
        lorebook_id: lettuce_types::LorebookId,
    ) -> rusqlite::Result<Option<lettuce_context::fork_lorebook::Overlaid>> {
        overlaid_in(self.transaction, conversation_id, lorebook_id)
    }

    /// Marks the chat rows of `entry_id` that the chat's active branch sees as
    /// promoted (moved into the shared book), so they stop applying anywhere.
    /// Returns how many rows were marked.
    pub fn fork_lorebook_chat_mark_promoted(
        &self,
        conversation_id: &str,
        lorebook_id: lettuce_types::LorebookId,
        entry_id: &str,
        now: lettuce_types::TimestampMillis,
    ) -> rusqlite::Result<usize> {
        let rows = overlay_rows_in(self.transaction, conversation_id, &lorebook_id.to_string())?;
        let path = shown_path_in(self.transaction, conversation_id)?;
        let mut marked = 0;
        for row in lettuce_context::fork_lorebook::visible_rows(&rows, &path) {
            if row.entry_id != entry_id {
                continue;
            }
            marked += self.transaction.execute(
                "UPDATE fork_lorebook_changes SET promoted_at = ?2 WHERE id = ?1 AND promoted_at IS NULL",
                params![row.id, now.get()],
            )?;
        }
        Ok(marked)
    }

    /// Drops this chat's own version of `entry_id` (every changed, added or
    /// hidden entry when none) from the anchor on: a `reset` row, so a branch
    /// from before the anchor keeps its version. Returns the book as the chat
    /// sees it afterwards.
    pub fn fork_lorebook_chat_reset(
        &self,
        lorebook_id: lettuce_types::LorebookId,
        conversation_id: &str,
        entry_id: Option<&str>,
        provenance: &LorebookChangeProvenance,
        now: lettuce_types::TimestampMillis,
    ) -> Result<lettuce_context::fork_lorebook::Overlaid, ChatApplyError> {
        if provenance.anchor_message_id.is_empty() {
            return Err(ChatApplyError::NoAnchor);
        }
        let before = overlaid_in(self.transaction, conversation_id, lorebook_id)?
            .ok_or(ChatApplyError::NotFound)?;
        let mut targets: Vec<&String> = before
            .states
            .keys()
            .filter(|id| entry_id.is_none_or(|wanted| wanted == id.as_str()))
            .collect();
        targets.sort();
        let latest: Option<i64> = self.transaction.query_row(
            "SELECT MAX(created_at) FROM fork_lorebook_changes WHERE scope = 'chat' AND conversation_id = ?1",
            params![conversation_id],
            |row| row.get(0),
        )?;
        let at = latest.map_or(now.get(), |latest| now.get().max(latest + 1));
        for id in targets {
            let shown = before
                .details
                .entries
                .iter()
                .chain(before.deleted.iter())
                .find(|entry| entry.id.to_string() == *id);
            let before_json = match shown {
                Some(entry) => erased::Json::json(entry)?,
                None => "null".to_owned(),
            };
            self.transaction.execute(
                "INSERT INTO fork_lorebook_changes
                 (id, lorebook_id, entry_id, scope, kind, origin, conversation_id, branch_id,
                  anchor_message_id, anchor_variant, job_id, reverts_change_id, before_json, after_json, created_at)
                 VALUES (?1, ?2, ?3, 'chat', 'reset', ?4, ?5, ?6, ?7, ?8, '', '', ?9, 'null', ?10)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    lorebook_id.to_string(),
                    id,
                    provenance.origin.unwrap_or(LorebookChangeOrigin::ChatEditor).as_str(),
                    conversation_id,
                    provenance.branch_id,
                    provenance.anchor_message_id,
                    provenance.anchor_variant,
                    before_json,
                    at,
                ],
            )?;
        }
        Ok(overlaid_in(self.transaction, conversation_id, lorebook_id)?.ok_or(ChatApplyError::NotFound)?)
    }
}

mod erased {
    pub trait Json {
        fn json(&self) -> rusqlite::Result<String>;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> rusqlite::Result<String> {
            serde_json::to_string(self).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
        }
    }
}

/// Overlay rows for prompt assembly (`lettuce_context::fork_lorebook`).
#[derive(Debug)]
pub struct DatabaseLorebookOverlaySource(pub std::sync::Weak<Database>);

impl lettuce_context::fork_lorebook::LorebookOverlaySource for DatabaseLorebookOverlaySource {
    fn rows(&self, conversation_id: &str, lorebook_id: &str) -> Vec<lettuce_context::fork_lorebook::OverlayRow> {
        let Some(database) = self.0.upgrade() else {
            return Vec::new();
        };
        let Ok(connection) = database.connection() else {
            return Vec::new();
        };
        overlay_rows_in(&connection, conversation_id, lorebook_id).unwrap_or_else(|error| {
            tracing::warn!(%error, "lorebook chat overlay could not be read");
            Vec::new()
        })
    }

    fn alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

/// Where in a chat a write was made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatAnchor {
    pub branch_id: String,
    pub message_id: String,
    pub variant: String,
}

impl Database {
    /// The history of a book (or one entry), newest first.
    pub fn fork_lorebook_changes(
        &self,
        lorebook_id: &str,
        entry_id: Option<&str>,
    ) -> Result<Vec<LorebookChangeRow>, DatabaseError> {
        let connection = self.connection()?;
        Ok(list_in(&connection, lorebook_id, entry_id)?)
    }

    pub fn fork_lorebook_change_get(
        &self,
        id: &str,
    ) -> Result<Option<LorebookChangeRow>, DatabaseError> {
        let connection = self.connection()?;
        Ok(get_in(&connection, id)?)
    }

    /// A book as `conversation_id` sees it now.
    pub fn fork_lorebook_overlaid(
        &self,
        conversation_id: &str,
        lorebook_id: lettuce_types::LorebookId,
    ) -> Result<Option<lettuce_context::fork_lorebook::Overlaid>, DatabaseError> {
        let connection = self.connection()?;
        Ok(overlaid_in(&connection, conversation_id, lorebook_id)?)
    }

    /// `(message id, shown variant)` of a chat's active branch.
    pub fn fork_lorebook_shown_path(&self, conversation_id: &str) -> Result<Vec<(String, String)>, DatabaseError> {
        let connection = self.connection()?;
        Ok(shown_path_in(&connection, conversation_id)?)
    }

    /// Drops rows of deleted lorebooks and chat rows of deleted chats. Never
    /// by count (the user asked for an unbounded history).
    pub fn fork_lorebook_changes_prune(&self) -> Result<usize, DatabaseError> {
        let connection = self.connection()?;
        let books = connection.execute(
            "DELETE FROM fork_lorebook_changes WHERE lorebook_id NOT IN (SELECT id FROM lorebooks)",
            [],
        )?;
        let chats = connection.execute(
            "DELETE FROM fork_lorebook_changes WHERE scope = 'chat'
             AND conversation_id NOT IN (SELECT id FROM conversations)",
            [],
        )?;
        Ok(books + chats)
    }
}

const COLUMNS: &[&str] = &[
    "id",
    "lorebook_id",
    "entry_id",
    "scope",
    "kind",
    "origin",
    "conversation_id",
    "branch_id",
    "anchor_message_id",
    "anchor_variant",
    "job_id",
    "reverts_change_id",
    "before_json",
    "after_json",
    "promoted_at",
    "created_at",
];

pub(crate) fn read_backup_in(
    transaction: &rusqlite::Transaction<'_>,
) -> rusqlite::Result<lettuce_transfer::ForkLorebookBackup> {
    use crate::legacy::legacy_import_backup_adapter::read_rows;
    Ok(lettuce_transfer::ForkLorebookBackup {
        changes: read_rows(transaction, "fork_lorebook_changes", COLUMNS, None)?,
    })
}

pub(crate) fn insert_restored_in(
    transaction: &rusqlite::Transaction<'_>,
    backup: &lettuce_transfer::ForkLorebookBackup,
) -> rusqlite::Result<()> {
    use crate::legacy::legacy_import_backup_adapter::insert_rows;
    insert_rows(transaction, "fork_lorebook_changes", COLUMNS, &backup.changes)
}

pub(crate) const SYNC_KIND: &str = "fork_lorebook_change";
pub(crate) const SYNC_SCHEMA: &str = "fork.lorebook_change";
pub(crate) const SYNC_VERSION: u32 = 1;

/// History rows sync one by one after their lorebook. `conversation_id` is
/// not a reference: an optional reference to a missing row would be cleared,
/// and a chat row must keep its chat (an orphan is pruned instead).
pub(crate) const SYNC_ROWS: crate::sync::row_sync_adapter::RowTable =
    crate::sync::row_sync_adapter::RowTable {
        table: "fork_lorebook_changes",
        key: &["id"],
        immutable: false,
        columns: &[
            "lorebook_id",
            "entry_id",
            "scope",
            "kind",
            "origin",
            "conversation_id",
            "branch_id",
            "anchor_message_id",
            "anchor_variant",
            "job_id",
            "reverts_change_id",
            "before_json",
            "after_json",
            "promoted_at",
            "created_at",
        ],
        revision: false,
        identity: &[],
        references: &[
            crate::sync::row_sync_adapter::RowReference {
                column: "lorebook_id",
                table: "lorebooks",
                required: true,
            },
        ],
        scan_filter: None,
    };

#[cfg(test)]
#[path = "fork_lorebook_changes_tests.rs"]
mod tests;
