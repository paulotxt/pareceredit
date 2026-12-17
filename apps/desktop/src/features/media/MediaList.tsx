import { TriangleAlert } from "lucide-react";
import { useRef } from "react";
import { useTranslation } from "react-i18next";

import { watchPress } from "@/features/timeline/videoDrag";

import { formatDuration } from "@/lib/format";
import { cn } from "@/lib/cn";
import type { AssetView } from "@/lib/types";
import { proxyTaskOf, useAppStore } from "@/store/app";

import { ImportButtons } from "./ImportButtons";

/** Short labels for what is unusual about an asset. */
function Badges({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const badges = [
    asset.vfr && t("media.badge.vfr"),
    asset.hdr !== null && t("media.badge.hdr"),
    asset.rotation !== 0 && t("media.badge.rotated"),
    asset.audio.length > 1 && t("media.badge.multiAudio", { count: asset.audio.length }),
    asset.inOnedrive && t("media.badge.onedrive"),
  ].filter((badge): badge is string => typeof badge === "string");
  return (
    <span className="flex flex-wrap gap-1">
      {badges.map((badge) => (
        <span key={badge} className="rounded-sm bg-surface-raised px-1.5 py-0.5 text-xs text-muted">
          {badge}
        </span>
      ))}
    </span>
  );
}

function ProxyStatus({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const task = useAppStore((state) => proxyTaskOf(state.tasks, asset.fileName));
  if (asset.missing) {
    return (
      <span className="flex items-center gap-1 text-xs text-warning">
        <TriangleAlert className="size-3" aria-hidden />
        {t("media.missing")}
      </span>
    );
  }
  if (asset.proxyUrl !== null) return null;
  let text = t("media.proxyPending");
  if (task?.status === "queued") text = t("media.proxyQueued");
  if (task?.status === "running") {
    text = t("media.proxyRunning", { percent: Math.round((task.progress ?? 0) * 100) });
  }
  return <span className="text-xs text-muted">{text}</span>;
}

function Thumbnail({ asset }: { asset: AssetView }) {
  const sprite = asset.sprite;
  // The first tile of the sprite, scaled to the height of the row.
  const style =
    sprite === null
      ? undefined
      : {
          backgroundImage: `url("${sprite.url}")`,
          backgroundSize: `${sprite.columns * 100}% ${sprite.rows * 100}%`,
          backgroundPosition: "0 0",
        };
  return <span aria-hidden className="h-12 w-20 shrink-0 rounded-sm bg-black" style={style} />;
}

/** Every asset of the project. Clicking one selects it for the player. */
export function MediaList({ onOpen }: { onOpen: () => void }) {
  const { t } = useTranslation();
  const assets = useAppStore((state) => state.assets);
  const selected = useAppStore((state) => state.selectedAssetId);
  const selectAsset = useAppStore((state) => state.selectAsset);
  // The press in progress: when it became a drag to the timeline, the
  // click that ends it does not select the video.
  const press = useRef<{ dragged: () => boolean } | null>(null);

  return (
    <div className="flex min-h-0 w-full max-w-3xl flex-1 flex-col gap-4">
      <ImportButtons />
      {assets.length === 0 ? (
        <p className="text-sm text-muted">{t("sections.media.empty")}</p>
      ) : (
        <ul
          aria-label={t("media.listLabel")}
          className="flex min-h-0 flex-col gap-1 overflow-y-auto"
        >
          {assets.map((asset) => (
            <li key={asset.id}>
              <button
                type="button"
                aria-current={asset.id === selected ? "true" : undefined}
                title={t("media.dragHint")}
                onPointerDown={(event) => {
                  if (event.button === 0) press.current = watchPress(asset.id, event.nativeEvent);
                }}
                onClick={() => {
                  if (press.current?.dragged() === true) return;
                  selectAsset(asset.id);
                  onOpen();
                }}
                className={cn(
                  "flex w-full items-center gap-3 rounded-md border border-border px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-raised",
                  asset.id === selected ? "bg-surface-raised" : "bg-surface",
                )}
              >
                <Thumbnail asset={asset} />
                <span className="flex min-w-0 flex-1 flex-col gap-1">
                  <span className="truncate text-sm">{asset.fileName}</span>
                  <Badges asset={asset} />
                  <ProxyStatus asset={asset} />
                </span>
                <span className="font-mono text-xs text-muted">
                  {formatDuration(asset.durationMs * 1000)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
