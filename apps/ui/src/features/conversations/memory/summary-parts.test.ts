import { describe, expect, it } from "vitest";
import type { MemorySummaryPartView } from "@/api/generated/bindings";
import { budgetTokens, joinSummaryParts, nextCompress, nextMerge, summarizedUpTo } from "./summary-parts";

const part = (kind: MemorySummaryPartView["kind"], level: number, start: number, end: number, tokens = 10): MemorySummaryPartView => ({
  id: `${kind}-${start}`, kind, level, origin: "model", message_start: start, message_end: end, text: `${kind} ${start}`, token_count: tokens, pending: false, source_count: 0,
});

describe("summary parts helpers", () => {
  it("joins trimmed parts and drops empty ones", () => {
    expect(joinSummaryParts([" One. ", "", "Two."])).toBe("One.\n\nTwo.");
  });

  it("leaves the starting summary out of the budget", () => {
    expect(budgetTokens([part("seed", 0, 0, 6, 500), part("cycle", 0, 6, 12, 40)])).toBe(40);
  });

  it("picks a full level, else the lowest pair, else the two oldest parts", () => {
    const parts = [part("seed", 0, 0, 6), part("chapter", 1, 6, 18), part("chapter", 1, 18, 30), part("cycle", 0, 30, 36), part("cycle", 0, 36, 42)];
    expect(nextMerge(parts, 2)).toEqual([3, 4]);
    expect(nextMerge(parts.slice(0, 4), 2)).toEqual([1, 2]);
    expect(nextMerge([part("seed", 0, 0, 6), part("chapter", 2, 6, 30), part("chapter", 1, 30, 42), part("cycle", 0, 42, 48)], 2)).toEqual([1, 2]);
    expect(nextMerge([part("seed", 0, 0, 6), part("chapter", 3, 6, 54)], 2)).toEqual([]);
  });

  it("reports how far the parts reach", () => {
    expect(summarizedUpTo([part("chapter", 1, 0, 12), part("cycle", 0, 12, 18)])).toBe(18);
  });
});

describe("nextCompress", () => {
  it("leaves compress empty when a merge can still run", () => {
    const chapterAndPart = [part("chapter", 1, 0, 53, 3598), part("cycle", 0, 53, 65, 658)];
    expect(nextMerge(chapterAndPart, 2)).toEqual([0, 1]);
    expect(nextCompress(chapterAndPart, 4096)).toBeNull();
  });

  it("picks a single oversized chapter when there is nothing to merge", () => {
    const single = [part("chapter", 1, 0, 53, 5000)];
    expect(nextMerge(single, 2)).toEqual([]);
    expect(nextCompress(single, 4096)).toBe(0);
  });

  it("picks the largest of a leftover over-budget pair that nextMerge already consumed? no — leftover one unit", () => {
    const leftover = [part("seed", 0, 0, 0), part("chapter", 2, 0, 65, 4256)];
    expect(nextMerge(leftover, 2)).toEqual([]);
    expect(nextCompress(leftover, 4096)).toBe(1);
  });

  it("marks a part that already exceeds the whole budget even if a merge is planned", () => {
    const parts = [part("chapter", 1, 0, 53, 5000), part("cycle", 0, 53, 65, 100)];
    expect(nextMerge(parts, 2)).toEqual([0, 1]);
    expect(nextCompress(parts, 4096)).toBe(0);
  });
});
