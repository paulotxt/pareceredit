import { X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { cancelTask } from "@/lib/backend";
import { formatDuration } from "@/lib/format";
import { cn } from "@/lib/cn";
import type { TaskView } from "@/lib/types";
import { useAppStore } from "@/store/app";

const isActive = (task: TaskView): boolean => task.status === "queued" || task.status === "running";

function TaskRow({ task }: { task: TaskView }) {
  const { t, i18n } = useTranslation();
  const dismissTask = useAppStore((state) => state.dismissTask);
  const active = isActive(task);
  const percent = Math.round((task.progress ?? 0) * 100);
  const stageKey = `tasks.stage.${task.stage}`;
  const details = [
    t(`tasks.status.${task.status}`),
    // A stage this version has no text for is shown as sent, rather than hidden.
    task.status === "running" &&
      task.stage !== "" &&
      (i18n.exists(stageKey) ? t(stageKey as never) : task.stage),
    task.status === "running" &&
      t("tasks.elapsed", { time: formatDuration(task.elapsedMs * 1000) }),
    task.status === "running" &&
      task.etaMs !== null &&
      t("tasks.remaining", { time: formatDuration(task.etaMs * 1000) }),
  ].filter((part): part is string => typeof part === "string");

  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2">
      <div className="flex items-start justify-between gap-2">
        <span className="min-w-0 break-words text-sm">
          {t(`tasks.kind.${task.kind}`, { subject: task.subject })}
        </span>
        <Button
          variant="ghost"
          size="icon"
          className="size-6 shrink-0"
          aria-label={active ? t("tasks.cancel") : t("tasks.dismiss")}
          title={active ? t("tasks.cancel") : t("tasks.dismiss")}
          onClick={() => (active ? void cancelTask(task.id) : dismissTask(task.id))}
        >
          <X aria-hidden />
        </Button>
      </div>
      {task.status === "running" && (
        <div
          role="progressbar"
          aria-label={t("tasks.progress")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          className="h-1 overflow-hidden rounded-sm bg-surface-raised"
        >
          <div className="h-full bg-accent" style={{ width: `${percent}%` }} />
        </div>
      )}
      <span
        className={cn(
          "text-xs",
          task.status === "failed"
            ? "text-danger"
            : task.status === "succeeded"
              ? "text-success"
              : "text-muted",
        )}
      >
        {details.join(" · ")}
      </span>
      {task.status === "failed" && task.error !== null && (
        <span className="select-text break-words text-xs text-muted">
          {t("errors.detail", { detail: task.error })}
        </span>
      )}
    </li>
  );
}

/** Background work: queued, running and finished until dismissed. */
export function TaskList() {
  const { t } = useTranslation();
  const tasks = useAppStore((state) => state.tasks);
  const list = Object.values(tasks).sort((a, b) => b.id - a.id);
  return (
    <section aria-labelledby="tasks-title" className="flex min-h-0 flex-col gap-2">
      <h2 id="tasks-title" className="text-sm font-semibold">
        {t("tasks.title")}
      </h2>
      {list.length === 0 ? (
        <p className="text-sm text-muted">{t("tasks.empty")}</p>
      ) : (
        <ul className="flex min-h-0 flex-col gap-2 overflow-y-auto">
          {list.map((task) => (
            <TaskRow key={task.id} task={task} />
          ))}
        </ul>
      )}
    </section>
  );
}
