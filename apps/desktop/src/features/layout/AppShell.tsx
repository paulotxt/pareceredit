import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands } from "@/bindings";
import { useUiStore } from "@/store/ui";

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
  const version = useAppVersion();

  return (
    <div className="flex h-full">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
          <span className="text-sm text-muted">{t("topbar.noProject")}</span>
          {version !== null && (
            <span className="font-mono text-xs text-muted">{t("app.version", { version })}</span>
          )}
        </header>
        <div className="flex min-h-0 flex-1">
          <main className="flex min-w-0 flex-1 flex-col">
            <section className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 p-8">
              <h1 className="text-lg font-semibold">{t(`sections.${section}.title`)}</h1>
              <p className="text-sm text-muted">{t(`sections.${section}.empty`)}</p>
            </section>
            <section
              aria-label={t("timeline.label")}
              className="flex h-40 shrink-0 items-center justify-center border-t border-border bg-surface px-4"
            >
              <p className="text-sm text-muted">{t("timeline.empty")}</p>
            </section>
          </main>
          <aside
            aria-label={t("panel.label")}
            className="flex w-80 shrink-0 flex-col gap-2 border-l border-border bg-surface p-4"
          >
            <h2 className="text-sm font-semibold">{t("panel.title")}</h2>
            <p className="text-sm text-muted">{t("panel.empty")}</p>
          </aside>
        </div>
      </div>
    </div>
  );
}
