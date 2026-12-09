import { useTranslation } from "react-i18next";

import { formatDuration } from "@/lib/format";
import type { AssetView } from "@/lib/types";

type Sprite = NonNullable<AssetView["sprite"]>;

/** Height of the strip in pixels; the tiles are scaled to it. */
const STRIP_HEIGHT = 72;

/** One thumbnail per interval of the video; clicking one seeks there. */
export function ThumbnailStrip({
  sprite,
  onSeek,
}: {
  sprite: Sprite;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const scale = STRIP_HEIGHT / sprite.tileHeight;
  const width = sprite.tileWidth * scale;

  return (
    <ol className="flex h-full items-center overflow-x-auto">
      {Array.from({ length: sprite.count }, (_, index) => {
        const seconds = (index * sprite.intervalMs) / 1000;
        const column = index % sprite.columns;
        const row = Math.floor(index / sprite.columns);
        return (
          <li key={index} className="shrink-0">
            <button
              type="button"
              aria-label={t("timeline.thumbnail", { time: formatDuration(seconds * 1_000_000) })}
              onClick={() => onSeek(seconds)}
              className="block bg-black"
              style={{
                width,
                height: STRIP_HEIGHT,
                backgroundImage: `url("${sprite.url}")`,
                backgroundSize: `${sprite.columns * width}px ${sprite.rows * STRIP_HEIGHT}px`,
                backgroundPosition: `-${column * width}px -${row * STRIP_HEIGHT}px`,
              }}
            />
          </li>
        );
      })}
    </ol>
  );
}
