import { Download, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { commands } from "@/bindings";
import { Button } from "@/components/ui/button";
import { ImportPrompt } from "@/features/media/ImportButtons";
import { InfoPanel } from "@/features/media/InfoPanel";
import { MediaList } from "@/features/media/MediaList";
import { Player, type PlayerHandle } from "@/features/player/Player";
import { ProjectStart } from "@/features/project/ProjectStart";
import { SettingsView } from "@/features/settings/SettingsView";
import { TaskList } from "@/features/tasks/TaskList";
import { ThumbnailStrip } from "@/features/timeline/ThumbnailStrip";
import { closeProject, exportAsset } from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { useUiStore } from "@/store/ui";

import { Notices } from "./Notices";
import { Sidebar } from "./Sidebar";

/** Version reported by the Rust side; `null` outside Tauri (web build, tests). */
function useAppVersion(): string | null {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    commands
      .appInfo()
      .then((info) => {
        if (!cancelled) setVersion(info.version);
      })
      .catch(() => {
        // No Tauri IPC available: the version is simply not shown.
      });
    return () => {
      cancelled = true;
    };
  }, []);
  return version;
}

export function AppShell() {
  const { t } = useTranslation();
  const section = useUiStore((state) => state.section);
  const setSection = useUiStore((state) => state.setSection);
  const project = useAppStore((state) => state.project);
  const assets = useAppStore((state) => state.assets);
  const selectedId = useAppStore((state) => state.selectedAssetId);
  const selected = assets.find((asset) => asset.id === selectedId) ?? null;
  const version = useAppVersion();
  const player = useRef<PlayerHandle>(null);

  // Ctrl+E exports the selected asset from anywhere in the app.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.ctrlKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "e") {
        event.preventDefault();
        if (selected !== null) void exportAsset(selected);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected]);

  const hasProject = project !== null && project !== undefined;
  let content: ReactNode;
  if (section === "settings") {
    content = <SettingsView />;
  } else if (project === undefined) {
    content = <p className="text-sm text-muted">{t("start.loading")}</p>;
  } else if (section === "home" || section === "projects") {
    if (!hasProject || section === "projects") content = <ProjectStart />;
    else if (assets.length === 0) content = <ImportPrompt />;
    else if (selected === null)
      content = <p className="text-sm text-muted">{t("player.noSelection")}</p>;
    else content = <Player ref={player} asset={selected} />;
  } else if (section === "media") {
    content = hasProject ? (
      <MediaList onOpen={() => setSection("home")} />
    ) : (
      <p className="text-sm text-muted">{t("sections.media.needsProject")}</p>
    );
  } else {
    content = <p className="text-sm text-muted">{t(`sections.${section}.empty`)}</p>;
  }

  return (
    <div className="flex h-full">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <header
          aria-label={t("topbar.label")}
          className="flex h-12 shrink-0 items-center justify-between gap-4 border-b border-border px-4"
        >
          <div className="flex min-w-0 items-baseline gap-3">
            <span className="truncate text-sm">
              {hasProject ? (
                project.name
              ) : (
                <span className="text-muted">{t("topbar.noProject")}</span>
              )}
            </span>
            {hasProject && <span className="shrink-0 text-xs text-muted">{t("topbar.saved")}</span>}
          </div>
          <div className="flex shrink-0 items-center gap-2">
            {version !== null && (
              <span className="font-mono text-xs text-muted">{t("app.version", { version })}</span>
            )}
            {hasProject && (
              <>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={selected === null}
                  title={t("topbar.exportHint")}
                  onClick={() => {
                    if (selected !== null) void exportAsset(selected);
                  }}
                >
                  <Download aria-hidden />
                  {t("topbar.export")}
                </Button>
                <Button variant="ghost" size="sm" onClick={() => void closeProject()}>
                  <X aria-hidden />
                  {t("topbar.close")}
                </Button>
              </>
            )}
          </div>
        </header>
        <div className="flex min-h-0 flex-1">
          <main className="flex min-w-0 flex-1 flex-col">
            <section className="flex min-h-0 flex-1 flex-col items-center gap-4 overflow-y-auto p-6">
              <h1 className="self-start text-lg font-semibold">{t(`sections.${section}.title`)}</h1>
              <div className="flex min-h-0 w-full flex-1 flex-col items-center justify-center">
                {content}
              </div>
            </section>
            <section
              aria-label={t("timeline.label")}
              className="flex h-24 shrink-0 items-center border-t border-border bg-surface px-4"
            >
              {selected?.sprite ? (
                <ThumbnailStrip
                  sprite={selected.sprite}
                  onSeek={(seconds) => {
                    setSection("home");
                    player.current?.seek(seconds);
                  }}
                />
              ) : (
                <p className="w-full text-center text-sm text-muted">{t("timeline.empty")}</p>
              )}
            </section>
          </main>
          <aside
            aria-label={t("panel.label")}
            className="flex w-80 shrink-0 flex-col gap-6 overflow-y-auto border-l border-border bg-surface p-4"
          >
            {selected !== null ? (
              <InfoPanel asset={selected} />
            ) : (
              <section className="flex flex-col gap-2">
                <h2 className="text-sm font-semibold">{t("panel.title")}</h2>
                <p className="text-sm text-muted">{t("panel.empty")}</p>
              </section>
            )}
            {hasProject && <TaskList />}
          </aside>
        </div>
      </div>
      <Notices />
    </div>
  );
}
