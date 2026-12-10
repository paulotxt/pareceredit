import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { fetchHistory } from "@/lib/backend";
import { cn } from "@/lib/cn";
import type { HistoryEntryView } from "@/lib/types";
import { useAppStore } from "@/store/app";

/** Sentence for a command, from its kind; the same the undo button uses. */
export function useActionName(): (kind: string) => string {
  const { t, i18n } = useTranslation();
  return (kind) => {
    const key = `edits.action.${kind}`;
    return i18n.exists(key) ? t(key as never) : t("edits.action.other");
  };
}

/** The edits made to the open project: what undo and redo walk through. */
export function HistoryView() {
  const { t, i18n } = useTranslation();
  const actionName = useActionName();
  const projectId = useAppStore((state) => state.project?.id ?? null);
  // Every edit, undo and redo gives the project a new revision.
  const revision = useAppStore((state) => state.edits?.revision ?? null);
  const [entries, setEntries] = useState<HistoryEntryView[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    fetchHistory()
      .then((list) => {
        if (cancelled) return;
        setEntries(list);
        setFailed(false);
      })
      .catch((error: unknown) => {
        console.error(error);
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, revision]);

  if (failed) {
    return (
      <p role="alert" className="text-sm text-danger">
        {t("history.failed")}
      </p>
    );
  }
  if (entries === null) return <p className="text-sm text-muted">{t("start.loading")}</p>;
  if (entries.length === 0) {
    return <p className="text-sm text-muted">{t("sections.history.empty")}</p>;
  }

  const when = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "medium" });
  return (
    <div className="flex w-full max-w-xl flex-col gap-3 self-start">
      <p className="text-xs text-muted">{t("history.hint")}</p>
      <ol aria-label={t("history.listLabel")} className="flex flex-col gap-1">
        {entries.map((entry) => (
          <li
            key={entry.id}
            className={cn(
              "flex items-baseline justify-between gap-3 rounded-md border border-border px-3 py-2",
              entry.undone && "opacity-60",
            )}
          >
            <span className="min-w-0 text-sm first-letter:uppercase">
              {actionName(entry.kind)}
              {entry.undone && <span className="text-muted"> · {t("history.undone")}</span>}
            </span>
            <time
              dateTime={new Date(entry.at * 1000).toISOString()}
              className="shrink-0 font-mono text-xs text-muted"
            >
              {when.format(entry.at * 1000)}
            </time>
          </li>
        ))}
      </ol>
    </div>
  );
}
