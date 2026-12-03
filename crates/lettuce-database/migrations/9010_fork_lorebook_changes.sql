-- Fork-only (z1r1a3l/app): lorebook change history and per-chat overlays.
-- One row per entry change. `scope = 'global'` rows are the history of the
-- shared book (written by every entry write); `scope = 'chat'` rows are the
-- overlay of one conversation, visible on the branches whose shown path holds
-- `anchor_message_id` with `anchor_variant` ('' = any variant). Rows are
-- append-only except `promoted_at`; nothing is pruned by count, only rows whose
-- lorebook or (chat scope) conversation is gone.
CREATE TABLE fork_lorebook_changes (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(trim(id)) > 0),
    lorebook_id TEXT NOT NULL CHECK (length(trim(lorebook_id)) > 0),
    entry_id TEXT NOT NULL CHECK (length(trim(entry_id)) > 0),
    scope TEXT NOT NULL CHECK (scope IN ('global', 'chat')),
    kind TEXT NOT NULL CHECK (kind IN ('add', 'edit', 'delete', 'reset')),
    origin TEXT NOT NULL CHECK (origin IN ('library', 'chat_review', 'chat_editor', 'revert', 'promote')),
    conversation_id TEXT,
    branch_id TEXT NOT NULL DEFAULT '',
    anchor_message_id TEXT NOT NULL DEFAULT '',
    anchor_variant TEXT NOT NULL DEFAULT '',
    job_id TEXT NOT NULL DEFAULT '',
    reverts_change_id TEXT NOT NULL DEFAULT '',
    before_json TEXT NOT NULL CHECK (json_valid(before_json)),
    after_json TEXT NOT NULL CHECK (json_valid(after_json)),
    promoted_at INTEGER,
    created_at INTEGER NOT NULL,
    CHECK (scope <> 'chat' OR (conversation_id IS NOT NULL AND anchor_message_id <> ''))
) STRICT;
CREATE INDEX fork_lorebook_changes_entry_idx ON fork_lorebook_changes(lorebook_id, entry_id, created_at);
CREATE INDEX fork_lorebook_changes_chat_idx ON fork_lorebook_changes(conversation_id, lorebook_id, created_at);
