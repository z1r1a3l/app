// Fork (z1r1a3l): change history of one lorebook, newest first, with revert.
// Every entry write is recorded by the backend (fork_lorebook_changes); a
// revert is itself a change and can be reverted in turn.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Badge, Button, EmptyState, LoadingState, Sheet, toast } from "@lettuceai/crisp";
import { isApiFailure } from "@/api/client";
import type { ForkLorebookChangeView, LorebookView_Serialize } from "@/api/generated/bindings";
import { queryKeys } from "@/api/query-keys";
import { useApi } from "@/api/use-api";
import { FailureState } from "@/shared/ui/FailureState";
import { CHANGED_SINCE, historyQuery } from "./history-data";
import { WordDiff } from "./WordDiff";

const kindTone = { add: "accent", edit: "info", delete: "danger", reset: "warning" } as const;

function ChangeCard({
  change,
  busy,
  conflict,
  onRevert,
}: {
  change: ForkLorebookChangeView;
  busy: boolean;
  conflict: boolean;
  onRevert: (force: boolean) => void;
}) {
  const { t, i18n } = useTranslation("fork-lorebook");
  const { before, after } = change;
  const title = (after ?? before)?.title || t("untitled");
  const when = new Date(change.created_at).toLocaleString(i18n.language);
  const titleChanged = before && after && before.title !== after.title;
  const keywordsChanged = before && after && before.keywords.join("\n") !== after.keywords.join("\n");
  const contentChanged = before && after && before.content !== after.content;
  const otherChanged =
    before && after && !titleChanged && !keywordsChanged && !contentChanged;
  return (
    <div className="space-y-2 rounded-2xl border border-line bg-surface-1 p-3" data-testid="lorebook-change">
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="min-w-0 flex-1 truncate text-sm font-medium text-fg">{title}</span>
        {change.scope === "chat" && <Badge tone="info">{t("history.thisChat")}</Badge>}
        <Badge tone={kindTone[change.kind]}>{t(`history.kind.${change.kind}`)}</Badge>
      </div>
      <p className="text-xs text-fg-3">
        {[`${t(`history.origin.${change.origin}`)}${change.conversation_id ? t("history.fromChat") : ""}`, when].join(" · ")}
      </p>
      {titleChanged && (
        <p className="text-sm text-fg-2">{t("history.titleChange", { before: before.title, after: after.title })}</p>
      )}
      {keywordsChanged && (
        <div className="space-y-1">
          <p className="text-xs text-fg-3">{t("review.keywords")}</p>
          <WordDiff before={before.keywords.join(", ")} after={after.keywords.join(", ")} />
        </div>
      )}
      {contentChanged && <WordDiff before={before.content} after={after.content} />}
      {otherChanged && <p className="text-sm text-fg-3">{t("history.settingsOnly")}</p>}
      {!before && after && <p className="line-clamp-4 whitespace-pre-wrap text-sm text-fg-2">{after.content}</p>}
      {before && !after && (
        <p className="line-clamp-4 whitespace-pre-wrap text-sm text-fg-3 line-through">{before.content}</p>
      )}
      {change.scope === "global" && change.kind !== "reset" &&
        (conflict ? (
          <div className="space-y-2 rounded-xl bg-fill p-2">
            <p className="text-sm text-fg-2">{t("history.changedSince")}</p>
            <Button size="sm" variant="secondary" loading={busy} onClick={() => onRevert(true)}>
              {t("history.revertAnyway")}
            </Button>
          </div>
        ) : (
          <Button size="sm" variant="ghost" loading={busy} onClick={() => onRevert(false)}>
            {t(`history.revert.${change.kind}`)}
          </Button>
        ))}
    </div>
  );
}

export function LorebookHistory({
  lorebookId,
  conversationId,
  beforeWrite,
  onReverted,
}: {
  lorebookId: string;
  /** In a chat: that chat's own changes are shown, other chats' are left out. */
  conversationId?: string;
  /** Runs before a revert (the library editor flushes its queued writes). */
  beforeWrite?: () => Promise<unknown>;
  onReverted?: (view: LorebookView_Serialize) => void;
}) {
  const { t } = useTranslation("fork-lorebook");
  const { t: common } = useTranslation();
  const api = useApi();
  const client = useQueryClient();
  const history = useQuery(historyQuery(api, lorebookId));
  const [busy, setBusy] = useState<string | null>(null);
  const [conflict, setConflict] = useState<string | null>(null);

  const revert = async (change: ForkLorebookChangeView, force: boolean) => {
    setBusy(change.id);
    try {
      await beforeWrite?.();
      const book = await api.call("lorebookGet", { lorebook_id: lorebookId });
      const view = await api.call("forkLorebookRevert", {
        client_operation_id: crypto.randomUUID(),
        change_id: change.id,
        expected_revision: book.lorebook.revision,
        force,
      });
      setConflict(null);
      onReverted?.(view);
      await client.invalidateQueries({ queryKey: queryKeys.lorebooks.all });
      toast.success(t("history.reverted"));
    } catch (error) {
      if (!force && isApiFailure(error) && error.code === "conflict" && error.message === CHANGED_SINCE) setConflict(change.id);
      else toast.error(common(`errors.code.${isApiFailure(error) ? error.code : "internal"}`));
    } finally {
      setBusy(null);
    }
  };

  if (history.isPending) return <LoadingState label={t("loading")} />;
  if (history.isError) return <FailureState error={history.error} onRetry={() => void history.refetch()} />;
  const changes = history.data.filter(
    (change) => change.scope === "global" || (conversationId !== undefined && change.conversation_id === conversationId),
  );
  if (changes.length === 0) return <EmptyState size="sm" title={t("history.empty")} description={t("history.emptyHint")} />;
  return (
    <div className="space-y-3 pb-1">
      <p className="text-xs text-fg-3">{t("history.intro")}</p>
      {changes.map((change) => (
        <ChangeCard
          key={change.id}
          change={change}
          busy={busy === change.id}
          conflict={conflict === change.id}
          onRevert={(force) => void revert(change, force)}
        />
      ))}
    </div>
  );
}

/** The history in its own sheet, for the library lorebook editor. */
export function LorebookHistorySheet({
  open,
  onClose,
  lorebookId,
  phone,
  beforeWrite,
  onReverted,
}: {
  open: boolean;
  onClose: () => void;
  lorebookId: string;
  phone: boolean;
  beforeWrite?: () => Promise<unknown>;
  onReverted?: (view: LorebookView_Serialize) => void;
}) {
  const { t } = useTranslation("fork-lorebook");
  return (
    <Sheet open={open} onClose={onClose} placement={phone ? "bottom" : "side"} size="lg" title={t("history.title")}>
      {open && (
        <LorebookHistory
          lorebookId={lorebookId}
          {...(beforeWrite ? { beforeWrite } : {})}
          {...(onReverted ? { onReverted } : {})}
        />
      )}
    </Sheet>
  );
}
