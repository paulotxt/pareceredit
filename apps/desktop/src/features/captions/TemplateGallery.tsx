import { Check } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { cn } from "@/lib/cn";
import { reportFailure } from "@/lib/backend";
import { useAppStore } from "@/store/app";

import { BUILTIN_FONT_URLS, ENGINE_WASM_URL } from "./engineAssets";
import type { EngineReply, EngineRequest } from "./engine.worker";
import { parseTemplate, SAMPLE_AT_US, sampleScene, templateLabel } from "./template";

/** Height of the pictures the engine draws; shown at half, for sharp text. */
const PICTURE_HEIGHT = 360;

function Thumbnail({ bitmap, ratio }: { bitmap: ImageBitmap | undefined; ratio: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    if (element === null || bitmap === undefined) return;
    element.width = bitmap.width;
    element.height = bitmap.height;
    element.getContext("2d")?.drawImage(bitmap, 0, 0);
  }, [bitmap]);
  return (
    <canvas
      ref={canvas}
      aria-hidden
      className="w-full rounded-sm bg-border"
      style={{ aspectRatio: String(ratio) }}
    />
  );
}

/**
 * The templates that ship with the app, each drawn by the subtitle engine
 * with a sample sentence: what the gallery shows is what the export draws.
 */
export function TemplateGallery({
  templates,
  current,
  width,
  height,
  onPick,
  columns = 2,
}: {
  /** Templates as JSON. */
  templates: readonly string[];
  /** Id of the template in use, if any. */
  current: string | null;
  /** Size of the export, for the shape of the pictures. */
  width: number;
  height: number;
  onPick: (template: string) => void;
  columns?: number;
}) {
  const { t } = useTranslation();
  const fonts = useAppStore((state) => state.fonts);
  const fontsKey = fonts.map((font) => font.url).join("\n");
  const [pictures, setPictures] = useState<Record<string, ImageBitmap>>({});
  // At most square: the size of the text follows the height of the frame,
  // so a wide picture this small would show it too small to judge.
  const ratio = Math.min(1, width > 0 && height > 0 ? width / height : 1);
  const parsed = useMemo(() => templates.map(parseTemplate), [templates]);
  const sample = t("captions.gallery.sample");

  useEffect(() => {
    if (typeof Worker === "undefined" || typeof OffscreenCanvas === "undefined") return;
    const engine = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
    engine.onerror = (event: ErrorEvent) => {
      reportFailure("captionEngine", event.message || "the subtitle engine did not start");
    };
    engine.onmessage = (event: MessageEvent<EngineReply>) => {
      const reply = event.data;
      if (reply.type === "snapshot") {
        setPictures((known) => ({ ...known, [reply.id]: reply.bitmap }));
      } else if (reply.type === "error") {
        reportFailure("captionEngine", reply.message);
      }
    };
    const post = (request: EngineRequest): void => engine.postMessage(request);
    post({
      type: "init",
      canvas: null,
      wasmUrl: ENGINE_WASM_URL,
      fontUrls: [...BUILTIN_FONT_URLS, ...fontsKey.split("\n").filter((url) => url !== "")],
    });
    const pictureHeight = PICTURE_HEIGHT;
    const pictureWidth = Math.max(1, Math.round(pictureHeight * ratio));
    for (const template of parsed) {
      post({
        type: "snapshot",
        id: template.id,
        json: sampleScene(template, sample),
        width: pictureWidth,
        height: pictureHeight,
        atUs: SAMPLE_AT_US,
      });
    }
    return () => engine.terminate();
  }, [parsed, ratio, sample, fontsKey]);

  return (
    <ul
      aria-label={t("captions.gallery.label")}
      className="grid gap-2"
      style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
    >
      {parsed.map((template, index) => {
        const chosen = template.id === current;
        return (
          <li key={template.id}>
            <button
              type="button"
              aria-pressed={chosen}
              onClick={() => onPick(templates[index] ?? "")}
              className={cn(
                "flex w-full flex-col gap-1 rounded-md border p-1 text-left text-xs transition-colors duration-150",
                chosen ? "border-accent" : "border-border hover:border-muted",
              )}
            >
              <Thumbnail bitmap={pictures[template.id]} ratio={ratio} />
              <span className="flex items-center gap-1 px-1">
                {chosen && <Check aria-hidden className="size-3 text-accent" />}
                {templateLabel(template)}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
