import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import type { ProjectSettingsView } from "@/bindings";
import { Button } from "@/components/ui/button";
import { Glossary } from "@/features/transcript/TranscriptPanel";
import { fetchProjectSettings, renameProject } from "@/lib/backend";
import { useSequenceOnScreen } from "@/store/app";

import { SequenceFormat } from "./SequenceFormat";

const FIELD = "h-8 rounded-sm border border-border bg-background px-2 text-sm";

/**
 * The settings of the open project (docs/ESPECIFICACAO.md §11, top bar): its
 * name, the terms given to the transcription, and where its file is.
 */
export function ProjectSettings({ onClose }: { onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const [view, setView] = useState<ProjectSettingsView | null>(null);
  const [failed, setFailed] = useState(false);
  const [name, setName] = useState("");
  const inSequence = useSequenceOnScreen();

  useEffect(() => {
    let alive = true;
    void fetchProjectSettings().then((loaded) => {
      if (!alive) return;
      if (loaded === null) setFailed(true);
      else {
        setView(loaded);
        setName(loaded.name);
      }
    });
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const rename = (event: FormEvent): void => {
    event.preventDefault();
    if (view === null || name.trim() === view.name) return;
    void renameProject(name).then((renamed) => {
      if (renamed !== null) {
        setView(renamed);
        setName(renamed.name);
      }
    });
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("projectSettings.title")}
        className="flex w-[28rem] flex-col gap-4 rounded-lg border border-border bg-surface p-5"
      >
        <h2 className="text-base font-semibold">{t("projectSettings.title")}</h2>
        {view === null ? (
          <p role="status" className="text-sm text-muted">
            {failed ? t("projectSettings.failed") : t("projectSettings.loading")}
          </p>
        ) : (
          <>
            <form className="flex flex-col gap-1 text-sm" onSubmit={rename}>
              <label htmlFor="project-name" className="text-muted">
                {t("projectSettings.name")}
              </label>
              <div className="flex gap-2">
                <input
                  id="project-name"
                  value={name}
                  maxLength={120}
                  onChange={(event) => setName(event.target.value)}
                  className={`${FIELD} flex-1`}
                />
                <Button
                  type="submit"
                  size="sm"
                  disabled={name.trim() === "" || name.trim() === view.name}
                >
                  {t("projectSettings.rename")}
                </Button>
              </div>
              <span className="text-xs text-muted">{t("projectSettings.nameHint")}</span>
            </form>
            <Glossary />
            {inSequence && <SequenceFormat />}
            <dl className="flex flex-col gap-2 text-sm">
              <div className="flex flex-col">
                <dt className="text-xs text-muted">{t("projectSettings.file")}</dt>
                <dd className="select-text break-all">{view.path}</dd>
              </div>
              <div className="flex flex-col">
                <dt className="text-xs text-muted">{t("projectSettings.created")}</dt>
                <dd>
                  {t("projectSettings.createdValue", {
                    date: new Date(view.createdAt * 1000).toLocaleString(i18n.language),
                    version: view.appVersion,
                  })}
                </dd>
              </div>
            </dl>
          </>
        )}
        <div className="flex justify-end">
          <Button variant="ghost" size="sm" onClick={onClose}>
            {t("projectSettings.close")}
          </Button>
        </div>
      </div>
    </div>
  );
}
