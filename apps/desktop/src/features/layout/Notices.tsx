import { X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { fileName } from "@/lib/format";
import { useAppStore, type Notice } from "@/store/app";

function NoticeBody({ notice }: { notice: Notice }) {
  const { t } = useTranslation();
  if (notice.kind === "error") {
    return (
      <>
        <strong className="text-sm">{t("errors.title")}</strong>
        <span className="text-sm">{t(`errors.${notice.code}`)}</span>
        {notice.detail !== "" && (
          <span className="select-text break-words text-xs text-muted">
            {t("errors.detail", { detail: notice.detail })}
          </span>
        )}
      </>
    );
  }
  if (notice.kind === "written") {
    return (
      <span className="select-text break-words text-sm">
        {t("notices.written", { path: notice.path })}
      </span>
    );
  }
  const { outcome } = notice;
  return (
    <>
      <span className="text-sm">
        {outcome.found === 0
          ? t("import.nothingFound")
          : t("import.summary", { count: outcome.imported, found: outcome.found })}
      </span>
      <ul className="flex max-h-40 flex-col gap-1 overflow-y-auto text-xs text-muted">
        {outcome.issues.map((issue) => (
          <li key={issue.path} className="break-words">
            {fileName(issue.path)}: {t(`import.issue.${issue.kind}`)}
          </li>
        ))}
      </ul>
    </>
  );
}

/** Messages that need the user's attention, stacked in a corner until closed. */
export function Notices() {
  const { t } = useTranslation();
  const notices = useAppStore((state) => state.notices);
  const dismissNotice = useAppStore((state) => state.dismissNotice);
  return (
    <div
      aria-label={t("notices.label")}
      role="region"
      aria-live="polite"
      className="pointer-events-none fixed bottom-4 right-4 z-10 flex w-96 flex-col gap-2"
    >
      {notices.map((notice) => (
        <div
          key={notice.id}
          role={notice.kind === "error" ? "alert" : "status"}
          className="pointer-events-auto flex items-start gap-2 rounded-md border border-border bg-surface-raised p-3"
        >
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <NoticeBody notice={notice} />
          </div>
          <Button
            variant="ghost"
            size="icon"
            className="size-6 shrink-0"
            aria-label={t("notices.dismiss")}
            onClick={() => dismissNotice(notice.id)}
          >
            <X aria-hidden />
          </Button>
        </div>
      ))}
    </div>
  );
}
