// Fork (z1r1a3l): word tokens for the entry diffs.
/** Words in any script (Cyrillic included), runs of spaces and punctuation as separate tokens. */
export function tokens(text: string): string[] {
  return text.match(/[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]+/gu) ?? [];
}
