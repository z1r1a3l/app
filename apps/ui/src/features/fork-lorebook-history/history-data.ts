// Fork (z1r1a3l): queries and constants of the lorebook change history.
import { queryOptions } from "@tanstack/react-query";
import type { ApiClient } from "@/api/client";
import { queryKeys } from "@/api/query-keys";

/** The conflict message of a revert whose entry changed again since. */
export const CHANGED_SINCE = "lorebook_entry_changed_since";

export const historyKey = (lorebookId: string) => [...queryKeys.lorebooks.all, "fork-history", lorebookId] as const;

export function historyQuery(api: ApiClient, lorebookId: string) {
  return queryOptions({
    queryKey: historyKey(lorebookId),
    queryFn: async () => (await api.call("forkLorebookHistory", { lorebook_id: lorebookId, entry_id: null })).changes,
  });
}
