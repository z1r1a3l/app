// Fork (z1r1a3l): where a lorebook write made from a chat goes: only this chat
// (an overlay anchored at a message, see crates/lettuce-context/src/fork_lorebook.rs)
// or the shared book. The last choice is remembered; "only this chat" is the default.
import { queryOptions } from "@tanstack/react-query";
import type { ApiClient } from "@/api/client";
import type {
  ForkLorebookApplyRequest_Deserialize,
  ForkLorebookChatBookView_Serialize,
  LorebookEntriesMutateRequest,
  LorebookView_Serialize,
} from "@/api/generated/bindings";
import { queryKeys } from "@/api/query-keys";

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

/** Under `lorebooks.all`, so every lorebook write refreshes it. */
export const chatBookKey = (conversationId: string, bookId: string) =>
  [...queryKeys.lorebooks.all, "fork-chat-book", conversationId, bookId] as const;

/** The book as this chat sees it on its active branch. */
export function chatBookQuery(api: ApiClient, conversationId: string, bookId: string) {
  return queryOptions({
    queryKey: chatBookKey(conversationId, bookId),
    queryFn: (): Promise<ForkLorebookChatBookView_Serialize> =>
      api.call("forkLorebookChatView", { conversation_id: conversationId, lorebook_id: bookId }),
  });
}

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
