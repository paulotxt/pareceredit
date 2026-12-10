import { Download, FolderOpen, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  downloadModel,
  fetchModels,
  pickModelToImport,
  removeModel,
  selectModel,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import type { ModelsView, ModelView, TaskView } from "@/lib/types";
import { activeTaskOf, useAppStore } from "@/store/app";

function ModelRow({
  model,
  task,
  onChanged,
}: {
  model: ModelView;
  task: TaskView | null;
  onChanged: () => void;
}) {
  const { t, i18n } = useTranslation();
  const size = (megabytes: number): string =>
    t("models.size", { size: megabytes.toLocaleString(i18n.language) });
  let status: string;
  if (task !== null)
    status = t("models.status.working", { percent: Math.round((task.progress ?? 0) * 100) });
  else if (model.installed) status = t("models.status.installed");
  else if (model.downloadedMb > 0)
    status = t("models.status.partial", { done: model.downloadedMb, size: model.sizeMb });
  else status = t("models.status.missing");

  return (
    <li
      className={cn(
        "flex flex-col gap-2 rounded-md border p-3",
        model.selected ? "border-accent" : "border-border",
      )}
    >
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-sm font-medium">{t(`models.name.${model.id}` as never)}</span>
        <span className="text-xs text-muted">{size(model.sizeMb)}</span>
      </div>
      <p className="text-xs text-muted">{t(`models.description.${model.id}` as never)}</p>
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span role="status" className={model.installed ? "text-success" : "text-muted"}>
          {status}
        </span>
        {model.recommended && <span className="text-accent">{t("models.recommended")}</span>}
        {model.selected && <span className="text-accent">{t("models.selected")}</span>}
      </div>
      <div className="flex flex-wrap gap-2">
        {model.installed && !model.selected && (
          <Button size="sm" onClick={() => void selectModel(model.id).then(onChanged)}>
            {t("models.use")}
          </Button>
        )}
        {!model.installed && task === null && (
          <Button size="sm" onClick={() => void downloadModel(model.id)}>
            <Download aria-hidden />
            {model.downloadedMb > 0 ? t("models.resume") : t("models.download")}
          </Button>
        )}
        {(model.installed || model.downloadedMb > 0) && task === null && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void removeModel(model.id).then(onChanged)}
          >
            <Trash2 aria-hidden />
            {t("models.remove")}
          </Button>
        )}
      </div>
    </li>
  );
}

/** The transcription models: which are here, which is used, and getting them. */
export function ModelsSettings() {
  const { t, i18n } = useTranslation();
  const [view, setView] = useState<ModelsView | null>(null);
  const [failed, setFailed] = useState(false);
  const tasks = useAppStore((state) => state.tasks);
  const working = Object.values(tasks).filter(
    (task) => task.kind === "model" && (task.status === "queued" || task.status === "running"),
  ).length;
  const finished = Object.values(tasks).filter(
    (task) => task.kind === "model" && task.status === "succeeded",
  ).length;

  const refresh = useCallback(() => {
    fetchModels()
      .then((models) => {
        setView(models);
        setFailed(false);
      })
      .catch((error: unknown) => {
        console.error(error);
        setFailed(true);
      });
  }, []);
  // Read again whenever a download or an import starts or ends.
  useEffect(refresh, [refresh, working, finished]);

  const gb = (tenths: number): string =>
    (tenths / 10).toLocaleString(i18n.language, { maximumFractionDigits: 1 });

  return (
    <section aria-labelledby="models-title" className="flex w-full max-w-xl flex-col gap-3">
      <h2 id="models-title" className="text-sm font-semibold">
        {t("models.title")}
      </h2>
      {failed && (
        <p role="alert" className="text-sm text-danger">
          {t("models.failed")}
        </p>
      )}
      {view !== null && (
        <>
          <p className="text-sm text-muted">
            {view.vramTenthsGb === null
              ? t("models.machine.noGpu", { ram: gb(view.ramTenthsGb) })
              : t("models.machine.gpu", {
                  ram: gb(view.ramTenthsGb),
                  vram: gb(view.vramTenthsGb),
                })}{" "}
            {view.usesGpu ? t("models.machine.onGpu") : t("models.machine.onCpu")}
          </p>
          <ul aria-label={t("models.listLabel")} className="flex flex-col gap-2">
            {view.models.map((model) => (
              <ModelRow
                key={model.id}
                model={model}
                task={activeTaskOf(tasks, "model", model.id)}
                onChanged={refresh}
              />
            ))}
          </ul>
          <div className="flex flex-col gap-1">
            <div>
              <Button size="sm" variant="ghost" onClick={() => void pickModelToImport()}>
                <FolderOpen aria-hidden />
                {t("models.import")}
              </Button>
            </div>
            <p className="text-xs text-muted">{t("models.importHint")}</p>
          </div>
        </>
      )}
    </section>
  );
}
