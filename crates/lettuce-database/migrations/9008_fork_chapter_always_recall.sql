-- Fork-only (z1r1a3l/app): per-chapter/arc "always recall" pins.
-- Marked folded units are injected even when the scene does not mention them.
-- Ids 9001+ never collide with upstream's sequential migrations.
CREATE TABLE fork_chapter_always_recall (
    unit_id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE INDEX fork_chapter_always_recall_conversation
    ON fork_chapter_always_recall (conversation_id);
