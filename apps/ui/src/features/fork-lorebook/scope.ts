// Fork (z1r1a3l): where a lorebook write made from a chat goes: only this chat
// (an overlay anchored at a message, see crates/lettuce-context/src/fork_lorebook.rs)
// or the shared book. The last choice is remembered; "only this chat" is the default.
import type { ApiClient } from "@/api/client";
import type {
  ForkLorebookApplyRequest_Deserialize,
  LorebookEntriesMutateRequest,
  LorebookView_Serialize,
} from "@/api/generated/bindings";

export type WriteScope = "chat" | "global";

const scopeKey = "lettuce.fork.lorebookScope";

export function loadScope(): WriteScope {
  try {
    return localStorage.getItem(scopeKey) === "global" ? "global" : "chat";
  } catch {
    return "chat";
  }
}

export function saveScope(scope: WriteScope): void {
  try {
    if (scope === "chat") localStorage.removeItem(scopeKey);
    else localStorage.setItem(scopeKey, scope);
  } catch {
    // storage unavailable: the choice lasts for this session only
  }
}

export { chatBookKey, chatBookQuery } from "@/features/fork-lorebook-history";

/** How an entry edited in the chat sheet is saved: through `forkLorebookApply` in `scope`. */
export function chatEntryWrite(
  api: ApiClient,
  { conversationId, scope, anchor }: { conversationId: string; scope: WriteScope; anchor: string | null },
): (request: LorebookEntriesMutateRequest) => Promise<LorebookView_Serialize> {
  return async (request) => {
    const apply: ForkLorebookApplyRequest_Deserialize = {
      // The editor reuses its key on retry; the scope is part of what is written.
      client_operation_id: `${request.client_operation_id}:${scope}`,
      lorebook_id: request.lorebook_id,
      expected_revision: request.expected_revision,
      scope,
      origin: "chat_editor",
      conversation_id: conversationId,
      anchor_message_id: anchor,
      changes: request.mutations.map((mutation) => ({ mutation, job_id: null })),
    };
    return (await api.call("forkLorebookApply", apply)).book;
  };
}
