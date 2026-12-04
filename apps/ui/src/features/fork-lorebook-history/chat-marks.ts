// Fork (z1r1a3l): the book as one chat sees it, and which of its entries are
// that chat's own version (prompt details label them).
import { queryOptions, useQueries } from "@tanstack/react-query";
import type { ApiClient } from "@/api/client";
import type { ForkLorebookChatBookView_Serialize } from "@/api/generated/bindings";
import { queryKeys } from "@/api/query-keys";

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

/** `lorebookId:entryId` of the entries this chat changed or added, in `bookIds`. */
export function useChatOwnEntries(api: ApiClient, conversationId: string, bookIds: readonly string[]): ReadonlySet<string> {
  const unique = [...new Set(bookIds)];
  const views = useQueries({ queries: unique.map((id) => ({ ...chatBookQuery(api, conversationId, id), retry: false })) });
  const own = new Set<string>();
  views.forEach((view, index) => {
    for (const id of [...(view.data?.changed ?? []), ...(view.data?.added ?? [])]) own.add(`${unique[index]}:${id}`);
  });
  return own;
}
