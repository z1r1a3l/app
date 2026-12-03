//! Fork-only (z1r1a3l/app): lorebook change history and chat overlays
//! (migration 9010) as rows of the provider graph.

use serde::{Deserialize, Serialize};

use crate::BackupSqlRow;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForkLorebookBackup {
    #[serde(default)]
    pub changes: Vec<BackupSqlRow>,
}

impl ForkLorebookBackup {
    /// Nothing to keep; the graph then leaves the field out, so a backup
    /// without lorebook history stays readable by upstream builds.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}
