//! Fork: when chapter merge cannot run or does not shrink the budget,
//! compress the largest cycle/chapter unit toward the remaining room.

use lettuce_memory::{MemorySummaryUnit, MemorySummaryUnitKind};

/// Index of the largest compactable unit when the active set is over budget.
#[must_use]
pub fn select_solo_compress(active: &[MemorySummaryUnit], token_budget: u32) -> Option<usize> {
    let compactable: Vec<usize> = active
        .iter()
        .enumerate()
        .filter(|(_, unit)| {
            matches!(
                unit.kind,
                MemorySummaryUnitKind::Cycle | MemorySummaryUnitKind::Chapter
            )
        })
        .map(|(index, _)| index)
        .collect();
    let used: u64 = compactable
        .iter()
        .map(|&index| u64::from(active[index].token_count))
        .sum();
    if used <= u64::from(token_budget) || compactable.is_empty() {
        return None;
    }
    compactable.into_iter().max_by_key(|&index| {
        (
            active[index].token_count,
            // Prefer the earliest window on a tie so the older chapter shrinks first.
            std::cmp::Reverse(active[index].window_start),
        )
    })
}

/// Word target that should leave the rest of the budget with a little slack.
#[must_use]
pub fn solo_word_limit(unit_tokens: u64, other_tokens: u64, token_budget: u32) -> u64 {
    let budget = u64::from(token_budget);
    let room = budget.saturating_sub(other_tokens);
    // Aim under the remaining room, and at most half the current unit, so a
    // later merge (if any) still has headroom.
    let target_tokens = (unit_tokens / 2).min(room.saturating_sub(room / 10).max(1));
    (target_tokens * 3 / 4).max(1)
}

#[cfg(test)]
mod tests {
    use lettuce_memory::{MemoryOrigin, MemorySummaryUnit, MemorySummaryUnitKind, MemorySummaryUnitScope};
    use lettuce_types::{
        ConversationBranchId, ConversationId, DynamicMemoryRunId, MemorySpaceId, MemorySummaryUnitId,
        TimestampMillis,
    };

    use super::{select_solo_compress, solo_word_limit};

    fn unit(kind: MemorySummaryUnitKind, level: u32, window: (u64, u64), tokens: u32) -> MemorySummaryUnit {
        MemorySummaryUnit {
            id: MemorySummaryUnitId::new(),
            scope: MemorySummaryUnitScope {
                space_id: MemorySpaceId::new(),
                conversation_id: ConversationId::new(),
                branch_id: ConversationBranchId::new(),
            },
            created_by_run_id: DynamicMemoryRunId::new(),
            kind,
            level,
            origin: MemoryOrigin::Model,
            window_start: window.0,
            window_end: window.1,
            time_start: None,
            time_end: None,
            text: "Part.".into(),
            token_count: tokens,
            created_at: TimestampMillis::new(1),
        }
    }

    #[test]
    fn solo_picks_the_largest_unit_when_a_chapter_and_part_exceed_the_budget() {
        let active = vec![
            unit(MemorySummaryUnitKind::Chapter, 1, (0, 53), 3598),
            unit(MemorySummaryUnitKind::Cycle, 0, (53, 65), 658),
        ];
        assert_eq!(select_solo_compress(&active, 4096), Some(0));
    }

    #[test]
    fn solo_picks_a_single_oversized_chapter() {
        let active = vec![unit(MemorySummaryUnitKind::Chapter, 1, (0, 53), 5000)];
        assert_eq!(select_solo_compress(&active, 4096), Some(0));
    }

    #[test]
    fn solo_skips_when_under_budget_or_only_a_seed() {
        let under = vec![
            unit(MemorySummaryUnitKind::Chapter, 1, (0, 20), 1000),
            unit(MemorySummaryUnitKind::Cycle, 0, (20, 30), 200),
        ];
        assert_eq!(select_solo_compress(&under, 4096), None);
        let seed = vec![unit(MemorySummaryUnitKind::Seed, 0, (0, 0), 8000)];
        assert_eq!(select_solo_compress(&seed, 4096), None);
    }

    #[test]
    fn solo_word_limit_targets_room_left_in_the_budget() {
        // 3598 chapter + 658 part vs 4096: room for the chapter is 3438,
        // half of 3598 is 1799, words ≈ 1349.
        assert_eq!(solo_word_limit(3598, 658, 4096), 1349);
        assert_eq!(solo_word_limit(5000, 0, 4096), 1875);
        assert_eq!(solo_word_limit(1, 0, 4096), 1);
    }
}
