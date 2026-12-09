import { FilePlus, FolderOpen } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { createProject, openProject } from "@/lib/backend";
import { useAppStore } from "@/store/app";

/** Shown while no project is open: create, open, or pick a recent one. */
export function ProjectStart() {
  const { t, i18n } = useTranslation();
  const recents = useAppStore((state) => state.recents);

  return (
    <div className="flex w-full max-w-xl flex-col gap-6">
      <p className="text-sm text-muted">{t("start.intro")}</p>
      <div className="flex gap-3">
        <Button variant="primary" onClick={() => void createProject()}>
          <FilePlus aria-hidden />
          {t("start.new")}
        </Button>
        <Button onClick={() => void openProject()}>
          <FolderOpen aria-hidden />
          {t("start.open")}
        </Button>
      </div>
      <section aria-labelledby="recent-projects" className="flex flex-col gap-2">
        <h2 id="recent-projects" className="text-sm font-semibold">
          {t("start.recent")}
        </h2>
        {recents.length === 0 ? (
          <p className="text-sm text-muted">{t("start.noRecent")}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {recents.map((recent) => (
              <li key={recent.path}>
                <button
                  type="button"
                  onClick={() => void openProject(recent.path)}
                  className="flex w-full flex-col rounded-md border border-border bg-surface px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-raised"
                >
                  <span className="text-sm">{recent.name}</span>
                  <span className="truncate text-xs text-muted">{recent.path}</span>
                  <span className="text-xs text-muted">
                    {t("start.openedOn", {
                      date: new Date(recent.openedAt * 1000).toLocaleDateString(i18n.language),
                    })}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
