import { Check, Pencil, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { LOW_CONFIDENCE } from "@/features/transcript/TranscriptPanel";
import { correctWord, setOperationState } from "@/lib/backend";
import { formatPrecise } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView, OperationView, WordView } from "@/lib/types";
import { useAppStore } from "@/store/app";

/** A cut of silence under this confidence is on the edge: worth a look. */
const EDGE_CONFIDENCE = 75;
/** Reasons of the suggestions that come from the words. */
const SPEECH_REASONS = ["filler", "hesitation", "repeated", "unheard", "take"] as const;
type Reason = "silence" | (typeof SPEECH_REASONS)[number];

/** The label of a cut's reason; a reason not known here reads as a silence. */
function reasonOf(reason: string | null): Reason {
  return SPEECH_REASONS.find((known) => known === reason) ?? "silence";
}

export type ReviewItem =
  | { kind: "operation"; key: string; startMs: number; endMs: number; operation: OperationView }
  | { kind: "word"; key: string; startMs: number; endMs: number; word: WordView };

/**
 * The decisions worth a look, in the order they happen: cuts of silence on
 * the edge, fillers, takes and words the model was unsure of.
 */
export function reviewItems(
  operations: readonly OperationView[],
  words: readonly WordView[],
): ReviewItem[] {
  const items: ReviewItem[] = [];
  for (const operation of operations) {
    if (operation.state !== "suggested" || operation.kind !== "cut") continue;
    const speech = reasonOf(operation.reason) !== "silence";
    const edge = operation.reason === "silence" && (operation.confidence ?? 100) < EDGE_CONFIDENCE;
    if (speech || edge) {
      items.push({
        kind: "operation",
        key: `op-${operation.id}`,
        startMs: operation.startMs,
        endMs: operation.endMs,
        operation,
      });
    }
  }
  for (const word of words) {
    if (word.confidence < LOW_CONFIDENCE && !word.removed) {
      items.push({
        kind: "word",
        key: `word-${word.id}`,
        startMs: word.startMs,
        endMs: word.endMs,
        word,
      });
    }
  }
  return items.sort((a, b) => a.startMs - b.startMs || a.key.localeCompare(b.key));
}

function ItemRow({
  assetId,
  item,
  onSeek,
}: {
  assetId: number;
  item: ReviewItem;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(item.kind === "word" ? item.word.text : "");

  const accept = (): void => {
    if (item.kind === "operation") void setOperationState(assetId, item.operation.id, "accepted");
    else void correctWord(assetId, item.word.id, item.word.text);
  };
  const reject = (): void => {
    if (item.kind === "operation") void setOperationState(assetId, item.operation.id, "rejected");
    else setEditing(true);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLLIElement>): void => {
    if (event.ctrlKey || event.altKey || event.metaKey || editing) return;
    const key = event.key.toLowerCase();
    if (key === "a") accept();
    else if (key === "r") reject();
    else if (key === "arrowdown" || key === "arrowup") {
      const sibling =
        key === "arrowdown"
          ? event.currentTarget.nextElementSibling
          : event.currentTarget.previousElementSibling;
      if (sibling instanceof HTMLElement) sibling.focus();
    } else if (key === "enter") onSeek(item.startMs / 1000);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };

  const label =
    item.kind === "word"
      ? t("review.kind.word")
      : t(`review.kind.${reasonOf(item.operation.reason)}`);
  const detail =
    item.kind === "word"
      ? t("review.wordDetail", { text: item.word.text, percent: item.word.confidence })
      : item.operation.text !== null
        ? t("review.quote", { text: item.operation.text })
        : null;

  return (
    <li
      tabIndex={0}
      onKeyDown={onKeyDown}
      className="flex items-center gap-2 rounded-md border border-border p-2"
    >
      <button
        type="button"
        className="flex min-w-0 flex-1 flex-col text-left"
        title={t("cuts.item.goTo", { time: formatPrecise(item.startMs) })}
        onClick={() => onSeek(item.startMs / 1000)}
      >
        <span className="text-sm">{label}</span>
        <span className="font-mono text-xs text-muted">
          {t("cuts.item.range", {
            start: formatPrecise(item.startMs),
            end: formatPrecise(item.endMs),
          })}
        </span>
        {detail !== null && <span className="break-words text-xs text-muted">{detail}</span>}
      </button>
      {editing && item.kind === "word" ? (
        <input
          autoFocus
          value={text}
          aria-label={t("transcript.editWord", { word: item.word.text })}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            event.stopPropagation();
            if (event.key === "Enter") {
              setEditing(false);
              void correctWord(assetId, item.word.id, text);
            } else if (event.key === "Escape") setEditing(false);
          }}
          onBlur={() => setEditing(false)}
          className="h-7 w-24 rounded-sm border border-accent bg-background px-1 text-xs"
        />
      ) : (
        <>
          <Button
            variant="ghost"
            size="icon"
            className="size-7 shrink-0"
            aria-label={item.kind === "word" ? t("review.confirm") : t("cuts.item.accept")}
            title={item.kind === "word" ? t("review.confirm") : t("cuts.item.accept")}
            onClick={accept}
          >
            <Check aria-hidden />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            className="size-7 shrink-0"
            aria-label={item.kind === "word" ? t("transcript.correct") : t("cuts.item.reject")}
            title={item.kind === "word" ? t("transcript.correct") : t("cuts.item.reject")}
            onClick={reject}
          >
            {item.kind === "word" ? <Pencil aria-hidden /> : <X aria-hidden />}
          </Button>
        </>
      )}
    </li>
  );
}

/** One list for every decision the automation was unsure of. */
export function ReviewQueue({
  asset,
  onSeek,
}: {
  asset: AssetView;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const edits = useAppStore((state) => (state.edits?.assetId === asset.id ? state.edits : null));
  const transcript = useAppStore((state) =>
    state.transcript?.assetId === asset.id ? state.transcript : null,
  );
  const items = useMemo(
    () => reviewItems(edits?.operations ?? [], transcript?.words ?? []),
    [edits, transcript],
  );
  const list = useRef<HTMLUListElement>(null);

  // A, R and the arrows work with the queue open even before an item has
  // the focus: they go to the first item (the next one, after a decision).
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent): void => {
      if (event.ctrlKey || event.altKey || event.metaKey || isTyping(event.target)) return;
      const key = event.key.toLowerCase();
      if (!["a", "r", "arrowdown", "arrowup", "enter"].includes(key)) return;
      // An item with the focus handles its own keys.
      if (list.current === null || list.current.contains(document.activeElement)) return;
      if (key === "enter" && document.activeElement instanceof HTMLButtonElement) return;
      const first =
        key === "arrowup" ? list.current.lastElementChild : list.current.firstElementChild;
      if (!(first instanceof HTMLElement)) return;
      event.preventDefault();
      first.focus();
      if (key === "a" || key === "r" || key === "enter") {
        first.dispatchEvent(new globalThis.KeyboardEvent("keydown", { key, bubbles: true }));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <section aria-labelledby="review-title" className="flex flex-col gap-3">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="review-title" className="text-sm font-semibold">
          {t("review.title")}
        </h2>
        <span role="status" className="text-xs text-muted">
          {t("review.count", { count: items.length })}
        </span>
      </div>
      {items.length === 0 ? (
        <p className="text-sm text-muted">{t("review.empty")}</p>
      ) : (
        <>
          <ul ref={list} aria-label={t("review.listLabel")} className="flex flex-col gap-1">
            {items.map((item) => (
              <ItemRow key={item.key} assetId={asset.id} item={item} onSeek={onSeek} />
            ))}
          </ul>
          <p className="text-xs text-muted">{t("review.hint")}</p>
        </>
      )}
    </section>
  );
}
