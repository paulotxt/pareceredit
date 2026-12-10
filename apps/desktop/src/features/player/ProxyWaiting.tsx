import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { prepareAsset } from "@/lib/backend";
import type { AssetView } from "@/lib/types";
import { lastTaskOf, proxyTaskOf, useAppStore } from "@/store/app";

/**
 * What the player area shows while an asset has no proxy: that it is on its
 * way, or, when no task is making it (it failed, was cancelled or never
 * ran), why and a way to make it.
 */
export function ProxyWaiting({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const making = useAppStore((state) => proxyTaskOf(state.tasks, asset.fileName));
  const last = useAppStore((state) => lastTaskOf(state.tasks, "proxy", asset.fileName));

  // Without the original there is nothing to make a proxy from.
  if (asset.missing) return <p className="text-sm text-muted">{t("media.missing")}</p>;
  if (making !== null) return <p className="text-sm text-muted">{t("player.waitingProxy")}</p>;

  const failed = last?.status === "failed";
  return (
    <div className="flex max-w-md flex-col items-center gap-3 text-center">
      <p role={failed ? "alert" : undefined} className="text-sm text-muted">
        {failed ? t("player.proxyFailed") : t("player.noProxy")}
      </p>
      {failed && last.error !== null && (
        <p className="select-text break-words text-xs text-muted">
          {t("errors.detail", { detail: last.error })}
        </p>
      )}
      <Button onClick={() => void prepareAsset(asset.id)}>
        <RotateCcw aria-hidden />
        {t("player.makeProxy")}
      </Button>
    </div>
  );
}
