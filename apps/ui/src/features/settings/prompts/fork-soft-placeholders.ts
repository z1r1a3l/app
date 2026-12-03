import type { PromptKind } from "@/api/generated/bindings";

/**
 * Chat-style prompts treat their service placeholders (world information,
 * persona name, memories, ...) as a hint: a preset may omit any of them and
 * still generate, so a missing one is a warning, never a save blocker.
 * Task prompts (lorebook writers, summarizers, ...) keep the hard rule: their
 * placeholders carry the job's input. Mirrors `prompt_placeholders_are_soft`
 * in crates/lettuce-app/src/api/library/prompts.rs.
 */
const SOFT_KINDS: ReadonlySet<PromptKind> = new Set<PromptKind>([
  "direct_chat",
  "companion_chat",
  "group_chat_roleplay",
  "reply_helper_roleplay",
  "reply_helper_conversational",
]);

export const placeholdersBlockSave = (kind: PromptKind): boolean => !SOFT_KINDS.has(kind);
