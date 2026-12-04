// Fork (z1r1a3l): "only this chat" / "whole lorebook" for writes made from a chat.
import { useTranslation } from "react-i18next";
import { Segmented } from "@lettuceai/crisp";
import { saveScope, type WriteScope } from "./scope";

export function ScopeChoice({ value, onChange }: { value: WriteScope; onChange: (scope: WriteScope) => void }) {
  const { t } = useTranslation("fork-lorebook");
  return (
    <div className="space-y-1">
      <Segmented<WriteScope>
        size="sm"
        block
        aria-label={t("scope.label")}
        value={value}
        options={[
          { value: "chat", label: t("scope.chat") },
          { value: "global", label: t("scope.global") },
        ]}
        onChange={(scope) => {
          saveScope(scope);
          onChange(scope);
        }}
      />
      <p className="text-xs text-fg-3">{t(`scope.hint.${value}`)}</p>
    </div>
  );
}
