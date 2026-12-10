import { Combine, Pilcrow, Pin, PinOff, Scissors } from "lucide-react";
import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { correctWord, editCaptionBlocks, unpinCaptionBlock } from "@/lib/backend";
import { cn } from "@/lib/cn";
import { formatPrecise } from "@/lib/format";
import type { BlockEditView, CaptionBlockView } from "@/lib/types";

import { merge, pin, restyle, splitAt, toggleBreakAt } from "./blocks";
import { opaque, withRgb, type Style } from "./template";

/** Rows shown at first and added by "show more". */
const PAGE = 100;

function WordEditor({ text, onDone }: { text: string; onDone: (text: string | null) => void }) {
  const { t } = useTranslation();
  const [value, setValue] = useState(text);
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === "Enter") onDone(value.trim());
    else if (event.key === "Escape") onDone(null);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  return (
    <input
      // The field opens on request: it takes the focus.
      autoFocus
      aria-label={t("captions.blocks.correct", { word: text })}
      value={value}
      onChange={(event) => setValue(event.target.value)}
      onKeyDown={onKeyDown}
      onBlur={() => onDone(null)}
      className="h-6 w-24 rounded-sm border border-accent bg-background px-1 text-xs"
    />
  );
}

function BlockRow({
  assetId,
  block,
  next,
  templateStyle,
  onSeek,
}: {
  assetId: number;
  block: CaptionBlockView;
  next: CaptionBlockView | null;
  templateStyle: Style;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const [word, setWord] = useState<number | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const apply = (edits: BlockEditView[] | null): void => {
    if (edits !== null) void editCaptionBlocks(assetId, edits);
    setWord(null);
  };
  const ownStyle = block.style === null ? null : (JSON.parse(block.style) as Style);
  const color = ownStyle?.color ?? templateStyle.color;
  const selectedFirst = word !== null && block.lines[0]?.[0]?.id === word;

  return (
    <li
      className={cn(
        "flex flex-col gap-1 rounded-md border p-2",
        block.pinned !== null ? "border-accent/60" : "border-border",
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          className="font-mono text-xs text-muted hover:text-foreground"
          title={t("captions.blocks.goTo")}
          onClick={() => onSeek(block.startMs / 1000)}
        >
          {t("captions.blocks.range", {
            start: formatPrecise(block.startMs),
            end: formatPrecise(block.endMs),
          })}
        </button>
        <span className="text-xs text-muted">
          {block.pinned !== null ? t("captions.blocks.pinned") : t("captions.blocks.auto")}
        </span>
      </div>
      <div className="flex flex-col gap-0.5 text-sm">
        {block.lines.map((line, index) => (
          <div key={index} className="flex flex-wrap gap-x-1">
            {line.map((item) =>
              editing === item.id ? (
                <WordEditor
                  key={item.id}
                  text={item.text}
                  onDone={(text) => {
                    setEditing(null);
                    if (text !== null && text !== "" && text !== item.text)
                      void correctWord(assetId, item.id, text);
                  }}
                />
              ) : (
                <button
                  key={item.id}
                  type="button"
                  aria-pressed={word === item.id}
                  title={t("captions.blocks.wordHint")}
                  onClick={() => setWord(word === item.id ? null : item.id)}
                  onDoubleClick={() => setEditing(item.id)}
                  className={cn(
                    "rounded-sm px-0.5",
                    word === item.id ? "bg-accent text-background" : "hover:bg-border",
                  )}
                >
                  {item.text}
                </button>
              ),
            )}
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-1">
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          disabled={word === null || selectedFirst}
          aria-label={t("captions.blocks.split")}
          title={t("captions.blocks.split")}
          onClick={() => apply(word === null ? null : splitAt(block, word))}
        >
          <Scissors aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          disabled={word === null || selectedFirst}
          aria-label={t("captions.blocks.lineBreak")}
          title={t("captions.blocks.lineBreak")}
          onClick={() => apply(word === null ? null : toggleBreakAt(block, word))}
        >
          <Pilcrow aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          disabled={next === null}
          aria-label={t("captions.blocks.merge")}
          title={t("captions.blocks.merge")}
          onClick={() => apply(next === null ? null : merge(block, next))}
        >
          <Combine aria-hidden />
        </Button>
        {block.pinned === null ? (
          <Button
            variant="ghost"
            size="icon"
            className="size-7"
            aria-label={t("captions.blocks.pin")}
            title={t("captions.blocks.pin")}
            onClick={() => apply(pin(block))}
          >
            <Pin aria-hidden />
          </Button>
        ) : (
          <Button
            variant="ghost"
            size="icon"
            className="size-7"
            aria-label={t("captions.blocks.unpin")}
            title={t("captions.blocks.unpin")}
            onClick={() => {
              if (block.pinned !== null) void unpinCaptionBlock(assetId, block.pinned);
            }}
          >
            <PinOff aria-hidden />
          </Button>
        )}
        <label className="ml-auto flex items-center gap-1 text-xs text-muted">
          {t("captions.blocks.color")}
          <input
            type="color"
            aria-label={t("captions.blocks.color")}
            value={opaque(color)}
            onChange={(event) =>
              apply(
                restyle(
                  block,
                  JSON.stringify({
                    ...(ownStyle ?? templateStyle),
                    color: withRgb(color, event.target.value),
                  }),
                ),
              )
            }
            className="h-6 w-8 rounded-sm border border-border bg-background"
          />
        </label>
        {ownStyle !== null && (
          <Button
            variant="ghost"
            size="sm"
            className="h-7 px-2 text-xs"
            onClick={() => apply(restyle(block, null))}
          >
            {t("captions.blocks.templateStyle")}
          </Button>
        )}
      </div>
    </li>
  );
}

/**
 * The subtitle blocks. A block follows its words: its time changes by moving
 * words in or out of it (split, merge). Any edit pins it, so it survives new
 * cuts; unpinning gives it back to the automatic segmentation.
 */
export function BlockList({
  assetId,
  blocks,
  templateStyle,
  onSeek,
}: {
  assetId: number;
  blocks: readonly CaptionBlockView[];
  templateStyle: Style;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(PAGE);
  if (blocks.length === 0) {
    return <p className="text-xs text-muted">{t("captions.blocks.empty")}</p>;
  }
  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-muted">{t("captions.blocks.help")}</p>
      <ul aria-label={t("captions.blocks.label")} className="flex flex-col gap-2">
        {blocks.slice(0, shown).map((block, index) => (
          <BlockRow
            key={block.key}
            assetId={assetId}
            block={block}
            next={blocks[index + 1] ?? null}
            templateStyle={templateStyle}
            onSeek={onSeek}
          />
        ))}
      </ul>
      {blocks.length > shown && (
        <Button variant="ghost" size="sm" onClick={() => setShown(shown + PAGE)}>
          {t("captions.blocks.more", { count: Math.min(PAGE, blocks.length - shown) })}
        </Button>
      )}
    </div>
  );
}
