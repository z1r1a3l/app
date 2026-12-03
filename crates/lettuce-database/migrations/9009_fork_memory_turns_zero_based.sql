-- Fork-only (z1r1a3l/app): memory turn ranges may start at 0, as model cycle
-- windows do ("0-53"). Rebuilds fork_memory_turns with relaxed checks.
CREATE TABLE fork_memory_turns_next (
    memory_id TEXT NOT NULL PRIMARY KEY CHECK (length(trim(memory_id)) > 0),
    space_id TEXT NOT NULL CHECK (length(trim(space_id)) > 0),
    turn_start INTEGER NOT NULL CHECK (turn_start >= 0),
    turn_end INTEGER NOT NULL CHECK (turn_end >= 0 AND turn_end >= turn_start),
    updated_at INTEGER NOT NULL
) STRICT;
INSERT INTO fork_memory_turns_next (memory_id, space_id, turn_start, turn_end, updated_at)
    SELECT memory_id, space_id, turn_start, turn_end, updated_at FROM fork_memory_turns;
DROP TABLE fork_memory_turns;
ALTER TABLE fork_memory_turns_next RENAME TO fork_memory_turns;
CREATE INDEX fork_memory_turns_space_idx ON fork_memory_turns(space_id);
