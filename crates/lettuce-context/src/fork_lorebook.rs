//! Fork-only (z1r1a3l/app): chat overlays of lorebooks.
//!
//! A chat may change a shared lorebook only for itself. Each change is a row
//! anchored to the reply shown when it was made (`message id`, `variant`); a
//! row counts on a branch exactly when its anchor is on that branch's shown
//! path with that variant ('' matches any variant). Branching before the
//! anchor, regenerating or swiping it, or deleting it hides the change, and
//! returning to the branch shows it again, without copies per branch.
//! Changes fold in path order: an edit patches the fields it changed, an add
//! creates a chat-only entry, a delete hides the entry in this chat, a reset
//! drops everything the chat changed about the entry.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::{KeywordMatchMode, LorebookDetails, LorebookEntry, SecondaryKeywordLogic};

/// The fields one chat edit changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_keywords: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_logic: Option<SecondaryKeywordLogic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_mode: Option<KeywordMatchMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
}

fn changed<T: PartialEq + Clone>(before: &T, after: &T) -> Option<T> {
    (before != after).then(|| after.clone())
}

impl EntryPatch {
    /// What turns `before` into `after` (authored fields only).
    #[must_use]
    pub fn between(before: &LorebookEntry, after: &LorebookEntry) -> Self {
        Self {
            title: changed(&before.title, &after.title),
            enabled: changed(&before.enabled, &after.enabled),
            always_active: changed(&before.always_active, &after.always_active),
            keywords: changed(&before.keywords, &after.keywords),
            secondary_keywords: changed(&before.secondary_keywords, &after.secondary_keywords),
            secondary_logic: changed(&before.secondary_logic, &after.secondary_logic),
            case_sensitive: changed(&before.case_sensitive, &after.case_sensitive),
            match_mode: changed(&before.match_mode, &after.match_mode),
            content: changed(&before.content, &after.content),
            priority: changed(&before.priority, &after.priority),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn apply(&self, entry: &mut LorebookEntry) {
        macro_rules! set {
            ($($field:ident),*) => {$(
                if let Some(value) = &self.$field { entry.$field = value.clone(); }
            )*};
        }
        set!(
            title,
            enabled,
            always_active,
            keywords,
            secondary_keywords,
            secondary_logic,
            case_sensitive,
            match_mode,
            content,
            priority
        );
    }

    /// `self` then `later`: the later value of each field wins.
    #[must_use]
    pub fn then(mut self, later: &Self) -> Self {
        macro_rules! merge {
            ($($field:ident),*) => {$(
                if later.$field.is_some() { self.$field = later.$field.clone(); }
            )*};
        }
        merge!(
            title,
            enabled,
            always_active,
            keywords,
            secondary_keywords,
            secondary_logic,
            case_sensitive,
            match_mode,
            content,
            priority
        );
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    Add,
    Edit,
    Delete,
    Reset,
}

/// One stored chat change of a book.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayRow {
    pub id: String,
    pub entry_id: String,
    pub kind: OverlayKind,
    /// Edit: an `EntryPatch`; add: the whole `LorebookEntry`; else null.
    pub after: serde_json::Value,
    pub anchor_message_id: String,
    pub anchor_variant: String,
    pub created_at: i64,
}

/// `(message id, shown variant)` of each message on a branch's shown path,
/// oldest first.
pub type ShownPath = [(String, String)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryOverlayState {
    Changed,
    Added,
    Deleted,
}

/// A book as one chat sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlaid {
    pub details: LorebookDetails,
    /// Entries the chat changed or added (by entry id).
    pub states: HashMap<String, EntryOverlayState>,
    /// Shared entries this chat hides, as they are in the shared book.
    pub deleted: Vec<LorebookEntry>,
}

#[derive(Default)]
struct Fold {
    patch: Option<EntryPatch>,
    added: Option<LorebookEntry>,
    deleted: bool,
}

/// The rows of `rows` that count on `path`, in fold order.
#[must_use]
pub fn visible_rows<'a>(rows: &'a [OverlayRow], path: &ShownPath) -> Vec<&'a OverlayRow> {
    let positions: HashMap<&str, (usize, &str)> = path
        .iter()
        .enumerate()
        .map(|(index, (id, variant))| (id.as_str(), (index, variant.as_str())))
        .collect();
    let mut visible = rows
        .iter()
        .filter_map(|row| {
            let (position, variant) = positions.get(row.anchor_message_id.as_str())?;
            (row.anchor_variant.is_empty() || row.anchor_variant == *variant)
                .then_some((*position, row))
        })
        .collect::<Vec<_>>();
    visible.sort_by(|(a, left), (b, right)| {
        a.cmp(b)
            .then(left.created_at.cmp(&right.created_at))
            .then(left.id.cmp(&right.id))
    });
    visible.into_iter().map(|(_, row)| row).collect()
}

/// `details` as the chat whose `rows` they are sees it on `path`.
#[must_use]
pub fn resolve(details: &LorebookDetails, rows: &[OverlayRow], path: &ShownPath) -> Overlaid {
    let mut folds: HashMap<String, Fold> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for row in visible_rows(rows, path) {
        let fold = folds.entry(row.entry_id.clone()).or_insert_with(|| {
            order.push(row.entry_id.clone());
            Fold::default()
        });
        match row.kind {
            OverlayKind::Edit => {
                let Ok(patch) = serde_json::from_value::<EntryPatch>(row.after.clone()) else {
                    continue;
                };
                if let Some(added) = fold.added.as_mut() {
                    patch.apply(added);
                } else {
                    fold.patch = Some(fold.patch.take().unwrap_or_default().then(&patch));
                }
                fold.deleted = false;
            }
            OverlayKind::Add => {
                if let Ok(entry) = serde_json::from_value::<LorebookEntry>(row.after.clone()) {
                    fold.added = Some(entry);
                    fold.patch = None;
                    fold.deleted = false;
                }
            }
            OverlayKind::Delete => fold.deleted = true,
            OverlayKind::Reset => *fold = Fold::default(),
        }
    }
    let mut states = HashMap::new();
    let mut deleted = Vec::new();
    let global: HashSet<String> = details.entries.iter().map(|entry| entry.id.to_string()).collect();
    let mut entries = Vec::with_capacity(details.entries.len());
    for entry in &details.entries {
        let id = entry.id.to_string();
        match folds.get(&id) {
            Some(fold) if fold.deleted => {
                states.insert(id, EntryOverlayState::Deleted);
                deleted.push(entry.clone());
            }
            Some(Fold { patch: Some(patch), .. }) if !patch.is_empty() => {
                let mut entry = entry.clone();
                patch.apply(&mut entry);
                states.insert(id, EntryOverlayState::Changed);
                entries.push(entry);
            }
            _ => entries.push(entry.clone()),
        }
    }
    for id in order {
        if global.contains(&id) {
            continue;
        }
        let Some(fold) = folds.get(&id) else { continue };
        if let (Some(added), false) = (&fold.added, fold.deleted) {
            let mut added = added.clone();
            added.lorebook_id = details.book.id;
            states.insert(id, EntryOverlayState::Added);
            entries.push(added);
        }
    }
    for (ordinal, entry) in entries.iter_mut().enumerate() {
        entry.ordinal = u32::try_from(ordinal).unwrap_or(u32::MAX);
    }
    Overlaid {
        details: LorebookDetails {
            book: details.book.clone(),
            entries,
        },
        states,
        deleted,
    }
}

/// The database side, registered at start (prompt assembly has no database).
pub trait LorebookOverlaySource: Send + Sync {
    /// Every chat row of `lorebook_id` in `conversation_id`, unpromoted.
    fn rows(&self, conversation_id: &str, lorebook_id: &str) -> Vec<OverlayRow>;
    /// `false` once its database is closed; it is then forgotten.
    fn alive(&self) -> bool {
        true
    }
}

type Source = Arc<dyn LorebookOverlaySource>;

fn slot() -> &'static RwLock<Vec<Source>> {
    static SLOT: RwLock<Vec<Source>> = RwLock::new(Vec::new());
    &SLOT
}

/// Registers an open database's source.
pub fn set_overlay_source(source: Source) {
    let mut sources = slot()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    sources.retain(|known| known.alive());
    sources.push(source);
}

/// The chat rows of a book, from the first live database that has any.
#[must_use]
pub fn overlay_rows(conversation_id: &str, lorebook_id: &str) -> Vec<OverlayRow> {
    let sources = slot()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    sources
        .iter()
        .filter(|source| source.alive())
        .map(|source| source.rows(conversation_id, lorebook_id))
        .find(|rows| !rows.is_empty())
        .unwrap_or_default()
}

/// `details` as `conversation_id` sees them on `path` (unchanged when the
/// chat has no overlay for the book).
#[must_use]
pub fn overlay_details(
    conversation_id: &str,
    path: &ShownPath,
    details: LorebookDetails,
) -> LorebookDetails {
    let rows = overlay_rows(conversation_id, &details.book.id.to_string());
    if rows.is_empty() {
        return details;
    }
    resolve(&details, &rows, path).details
}

#[cfg(test)]
#[path = "fork_lorebook_tests.rs"]
mod tests;
