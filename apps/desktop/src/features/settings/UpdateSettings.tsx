import { RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { UpdaterView } from "@/bindings";
import { Button } from "@/components/ui/button";
import { checkForUpdate, fetchUpdater, installUpdate, type UpdateView } from "@/lib/backend";

type Found = { kind: "newest" } | { kind: "newer"; update: UpdateView };

/**
 * Updates: checked only when the user asks. A build without the update key
 * shows nothing here.
 */
export function UpdateSettings() {
  const { t } = useTranslation();
  const [updater, setUpdater] = useState<UpdaterView | null>(null);
  const [checking, setChecking] = useState(false);
  const [found, setFound] = useState<Found | null>(null);

  useEffect(() => {
    let alive = true;
    void fetchUpdater().then((view) => {
      if (alive) setUpdater(view);
    });
    return () => {
      alive = false;
    };
  }, []);

  if (updater === null || !updater.available) return null;

  const check = async (): Promise<void> => {
    setChecking(true);
    const result = await checkForUpdate();
    setChecking(false);
    if (result === undefined) return;
    setFound(result === null ? { kind: "newest" } : { kind: "newer", update: result });
  };

  return (
    <section aria-labelledby="update-title" className="flex flex-col gap-3">
      <h2 id="update-title" className="text-sm font-semibold">
        {t("settings.update.title")}
      </h2>
      <p className="text-sm text-muted">
        {t("settings.update.current", { version: updater.currentVersion })}
      </p>
      {found?.kind === "newest" && (
        <p role="status" className="text-sm">
          {t("settings.update.newest")}
        </p>
      )}
      {found?.kind === "newer" && (
        <div role="status" className="flex flex-col gap-2 text-sm">
          <p>{t("settings.update.newer", { version: found.update.version })}</p>
          {found.update.notes !== null && (
            <p className="whitespace-pre-line text-xs text-muted">{found.update.notes}</p>
          )}
          <p className="text-xs text-muted">{t("settings.update.closes")}</p>
          <div>
            <Button size="sm" onClick={() => void installUpdate()}>
              {t("settings.update.install")}
            </Button>
          </div>
        </div>
      )}
      <div>
        <Button size="sm" disabled={checking} onClick={() => void check()}>
          <RefreshCw aria-hidden />
          {checking ? t("settings.update.checking") : t("settings.update.check")}
        </Button>
      </div>
    </section>
  );
}
