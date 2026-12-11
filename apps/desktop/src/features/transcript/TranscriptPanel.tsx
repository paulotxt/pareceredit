import { Check, Eraser, FileText, Star, RotateCcw, Undo2, X, Zap } from "lucide-react";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  correctWord,
  deleteWords,
  loadGlossary,
  markWord,
  replaceText,
  restoreWords,
  saveGlossary,
  setOperationState,
  transcribeAsset,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import { formatPrecise } from "@/lib/format";
import type { AssetView, WordView } from "@/lib/types";
import { activeTaskOf, lastTaskOf, useAppStore } from "@/store/app";
import { playhead } from "@/store/playhead";

/**
 * Marks the one selected word as a highlight or an impact, or clears its mark:
 * the sound effects engine places a pop or a bass hit on marked words.
 */
function MarkButtons({
  level,
  onMark,
}: {
  level: string | null;
  onMark: (level: "highlight" | "impact" | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Button
        size="sm"
        variant="ghost"
        aria-pressed={level === "highlight"}
        title={t("transcript.markHint")}
        onClick={() => onMark(level === "highlight" ? null : "highlight")}
      >
        <Star aria-hidden />
        {level === "highlight" ? t("transcript.unmark") : t("transcript.markHighlight")}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        aria-pressed={level === "impact"}
        title={t("transcript.markHint")}
        onClick={() => onMark(level === "impact" ? null : "impact")}
      >
        <Zap aria-hidden />
        {level === "impact" ? t("transcript.unmark") : t("transcript.markImpact")}
      </Button>
    </>
  );
}

/** A word under this confidence is marked, and goes to the review queue. */
export const LOW_CONFIDENCE = 60;
/** A pause this long between two words starts a new paragraph. */
const PARAGRAPH_PAUSE_MS = 1000;

/** Index of the word playing at `ms`, or -1. */
export function wordAt(words: readonly WordView[], ms: number): number {
  let low = 0;
  let high = words.length - 1;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const word = words[middle];
    if (word === undefined) break;
    if (word.startMs <= ms) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  const word = words[found];
  return word !== undefined && ms < word.endMs ? found : -1;
}

/** Groups word indexes into paragraphs, split at long pauses. */
export function paragraphs(words: readonly WordView[]): number[][] {
  const groups: number[][] = [];
  words.forEach((word, index) => {
    const previous = words[index - 1];
    const last = groups[groups.length - 1];
    if (
      last === undefined ||
      previous === undefined ||
      word.startMs - previous.endMs >= PARAGRAPH_PAUSE_MS
    ) {
      groups.push([index]);
    } else {
      last.push(index);
    }
  });
  return groups;
}

interface Selection {
  /** The transcript the selection was made in: another one makes it void. */
  key: string;
  anchor: number;
  focus: number;
}

function selectedRange(selection: Selection | null): [number, number] | null {
  if (selection === null) return null;
  return [Math.min(selection.anchor, selection.focus), Math.max(selection.anchor, selection.focus)];
}

/** The terms of the project, given to the transcription. */
export function Glossary() {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [saved, setSaved] = useState("");
  useEffect(() => {
    let cancelled = false;
    void loadGlossary().then((terms) => {
      if (cancelled || terms === null) return;
      setText(terms.join(", "));
      setSaved(terms.join(", "));
    });
    return () => {
      cancelled = true;
    };
  }, []);
  const save = (): void => {
    if (text === saved) return;
    const terms = text
      .split(",")
      .map((term) => term.trim())
      .filter((term) => term !== "");
    void saveGlossary(terms).then((ok) => {
      if (ok) setSaved(text);
    });
  };
  return (
    <label className="flex flex-col gap-1 text-xs">
      <span className="text-muted">{t("transcript.glossary")}</span>
      <input
        value={text}
        placeholder={t("transcript.glossaryPlaceholder")}
        onChange={(event) => setText(event.target.value)}
        onBlur={save}
        className="h-7 rounded-sm border border-border bg-background px-2 text-xs"
      />
    </label>
  );
}

function Replace({ assetId }: { assetId: number }) {
  const { t } = useTranslation();
  const [find, setFind] = useState("");
  const [replacement, setReplacement] = useState("");
  const [done, setDone] = useState<number | null>(null);
  const submit = (event: FormEvent): void => {
    event.preventDefault();
    if (find.trim() === "" || replacement.trim() === "") return;
    void replaceText(assetId, find, replacement).then((count) => setDone(count));
  };
  return (
    <form
      onSubmit={submit}
      className="flex flex-col gap-1"
      aria-label={t("transcript.replace.label")}
    >
      <div className="flex gap-1">
        <input
          value={find}
          aria-label={t("transcript.replace.find")}
          placeholder={t("transcript.replace.find")}
          onChange={(event) => {
            setFind(event.target.value);
            setDone(null);
          }}
          className="h-7 min-w-0 flex-1 rounded-sm border border-border bg-background px-2 text-xs"
        />
        <input
          value={replacement}
          aria-label={t("transcript.replace.with")}
          placeholder={t("transcript.replace.with")}
          onChange={(event) => {
            setReplacement(event.target.value);
            setDone(null);
          }}
          className="h-7 min-w-0 flex-1 rounded-sm border border-border bg-background px-2 text-xs"
        />
      </div>
      <div className="flex items-center justify-between gap-2">
        <span role="status" className="text-xs text-muted">
          {done !== null && t("transcript.replace.done", { count: done })}
        </span>
        <Button type="submit" size="sm" variant="ghost">
          {t("transcript.replace.all")}
        </Button>
      </div>
    </form>
  );
}

function WordEditor({ word, onDone }: { word: WordView; onDone: (text: string | null) => void }) {
  const { t } = useTranslation();
  const [text, setText] = useState(word.text);
  return (
    <input
      autoFocus
      value={text}
      aria-label={t("transcript.editWord", { word: word.text })}
      onChange={(event) => setText(event.target.value)}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === "Enter") onDone(text);
        else if (event.key === "Escape") onDone(null);
      }}
      onBlur={() => onDone(null)}
      className="mx-0.5 h-6 w-28 rounded-sm border border-accent bg-background px-1 text-sm"
    />
  );
}

/** The transcript of an asset: read it, play it, and edit the video by its text. */
export function TranscriptPanel({
  asset,
  onSeek,
}: {
  asset: AssetView;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const transcript = useAppStore((state) =>
    state.transcript?.assetId === asset.id ? state.transcript : null,
  );
  const running = useAppStore((state) =>
    activeTaskOf(state.tasks, "transcription", asset.fileName),
  );
  const last = useAppStore((state) => lastTaskOf(state.tasks, "transcription", asset.fileName));
  const effects = useAppStore((state) =>
    state.effects?.assetId === asset.id ? state.effects : null,
  );
  // The level of each marked word: what the effects engine reads.
  const marks = useMemo(
    () => new Map((effects?.marks ?? []).map((mark) => [mark.wordId, mark.level])),
    [effects],
  );
  const [selected, setSelection] = useState<Selection | null>(null);
  const [editingAt, setEditingAt] = useState<{ key: string; index: number } | null>(null);
  const spans = useRef<(HTMLSpanElement | null)[]>([]);
  const words = useMemo(() => transcript?.words ?? [], [transcript]);
  const groups = useMemo(() => paragraphs(words), [words]);
  // A new transcript, or another asset: what was selected no longer applies.
  const key = `${transcript?.assetId ?? ""}:${transcript?.model ?? ""}:${words.length}`;
  const selection = selected?.key === key ? selected : null;
  const editing = editingAt?.key === key ? editingAt.index : null;
  const setEditing = (index: number | null): void =>
    setEditingAt(index === null ? null : { key, index });
  const range = selectedRange(selection);
  const chosen = range === null ? [] : words.slice(range[0], range[1] + 1);

  // The word being played is marked, outside React, on every frame.
  useEffect(() => {
    const elements = spans.current;
    let frame = 0;
    let current = -1;
    const follow = (): void => {
      const index = wordAt(words, playhead.seconds * 1000);
      if (index !== current) {
        elements[current]?.removeAttribute("data-current");
        const span = elements[index];
        span?.setAttribute("data-current", "true");
        span?.scrollIntoView({ block: "nearest" });
        current = index;
      }
      frame = requestAnimationFrame(follow);
    };
    frame = requestAnimationFrame(follow);
    return () => {
      cancelAnimationFrame(frame);
      elements[current]?.removeAttribute("data-current");
    };
  }, [words]);

  const indexOf = (event: MouseEvent<HTMLElement>): number | null => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-word]");
    const value = target?.dataset.word;
    return value === undefined ? null : Number(value);
  };
  const onClick = (event: MouseEvent<HTMLElement>): void => {
    const index = indexOf(event);
    const word = index === null ? undefined : words[index];
    if (index === null || word === undefined) return;
    setSelection(
      event.shiftKey && selection !== null
        ? { key, anchor: selection.anchor, focus: index }
        : { key, anchor: index, focus: index },
    );
    if (!event.shiftKey) onSeek(word.startMs / 1000);
  };
  const onDoubleClick = (event: MouseEvent<HTMLElement>): void => {
    const index = indexOf(event);
    if (index !== null) setEditing(index);
  };

  const allRemoved = chosen.length > 0 && chosen.every((word) => word.removed);
  const removeOrRestore = (): void => {
    if (chosen.length === 0) return;
    const ids = chosen.map((word) => word.id);
    void (allRemoved ? restoreWords(asset.id, ids) : deleteWords(asset.id, ids));
  };
  const suggestion = chosen.find((word) => word.suggestion !== null)?.suggestion ?? null;
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.key === "Delete" || event.key === "Backspace") removeOrRestore();
    else if (event.key === "Escape") setSelection(null);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const finishEditing = (index: number, text: string | null): void => {
    setEditing(null);
    const word = words[index];
    if (word === undefined || text === null) return;
    if (text.trim() !== "" && (text.trim() !== word.text || word.confidence < 100)) {
      void correctWord(asset.id, word.id, text);
    }
  };

  const analysing = !asset.analysed;
  const failed = running === null && last?.status === "failed";
  let state: string;
  if (asset.audio.length === 0) state = t("transcript.state.noAudio");
  else if (running !== null)
    state = t("transcript.state.running", { percent: Math.round((running.progress ?? 0) * 100) });
  else if (failed) state = t("transcript.state.failed");
  else if (transcript === null || transcript.model === null)
    state = analysing ? t("transcript.state.waitingAnalysis") : t("transcript.state.none");
  else state = t("transcript.state.done", { count: words.length });

  const canTranscribe = asset.audio.length > 0 && !analysing && running === null && !asset.missing;
  const hasWords = transcript !== null && transcript.model !== null;

  return (
    <section aria-labelledby="transcript-title" className="flex min-h-0 flex-col gap-3">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="transcript-title" className="text-sm font-semibold">
          {t("transcript.title")}
        </h2>
        <span role="status" className={cn("text-xs", failed ? "text-danger" : "text-muted")}>
          {state}
        </span>
      </div>
      {failed && last?.error !== null && last?.error !== undefined && (
        <p role="alert" className="select-text break-words text-xs text-muted">
          {t("errors.detail", { detail: last.error })}
        </p>
      )}
      <Button
        variant={hasWords ? "ghost" : "primary"}
        disabled={!canTranscribe}
        onClick={() => void transcribeAsset(asset.id)}
      >
        {hasWords || failed ? <RotateCcw aria-hidden /> : <FileText aria-hidden />}
        {hasWords ? t("transcript.again") : failed ? t("transcript.retry") : t("transcript.start")}
      </Button>
      {hasWords && transcript !== null && transcript.model !== null && (
        <p className="text-xs text-muted">
          {t("transcript.model", { model: t(`models.name.${transcript.model}` as never) })}
        </p>
      )}
      <Glossary />

      {hasWords && (
        <>
          <div className="flex flex-wrap items-center gap-1" aria-label={t("transcript.tools")}>
            <Button
              size="sm"
              variant="ghost"
              disabled={chosen.length === 0}
              onClick={removeOrRestore}
              title={t("transcript.deleteHint")}
            >
              {allRemoved ? <Undo2 aria-hidden /> : <Eraser aria-hidden />}
              {allRemoved ? t("transcript.restore") : t("transcript.delete")}
            </Button>
            {suggestion !== null && (
              <>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void setOperationState(asset.id, suggestion, "accepted")}
                >
                  <Check aria-hidden />
                  {t("transcript.acceptSuggestion")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void setOperationState(asset.id, suggestion, "rejected")}
                >
                  <X aria-hidden />
                  {t("transcript.rejectSuggestion")}
                </Button>
              </>
            )}
            {chosen.length === 1 && range !== null && (
              <Button size="sm" variant="ghost" onClick={() => setEditing(range[0])}>
                {t("transcript.correct")}
              </Button>
            )}
            {chosen.length === 1 && chosen[0] !== undefined && !chosen[0].removed && (
              <MarkButtons
                level={marks.get(chosen[0].id) ?? null}
                onMark={(level) => {
                  const word = chosen[0];
                  if (word !== undefined) void markWord(asset.id, word.id, level);
                }}
              />
            )}
          </div>
          {chosen.length > 0 && range !== null && (
            <p className="text-xs text-muted">
              {t("transcript.selection", {
                count: chosen.length,
                start: formatPrecise(words[range[0]]?.startMs ?? 0),
                end: formatPrecise(words[range[1]]?.endMs ?? 0),
              })}
            </p>
          )}
          <div
            role="textbox"
            aria-readonly
            aria-multiline
            aria-label={t("transcript.text")}
            tabIndex={0}
            onKeyDown={onKeyDown}
            onClick={onClick}
            onDoubleClick={onDoubleClick}
            className="flex max-h-[28rem] min-h-24 flex-col gap-2 overflow-y-auto rounded-md border border-border p-2 text-sm leading-relaxed focus:outline-none focus-visible:ring-1 focus-visible:ring-accent"
          >
            {groups.map((group) => (
              <p key={group[0]}>
                {group.map((index) => {
                  const word = words[index];
                  if (word === undefined) return null;
                  if (editing === index) {
                    return (
                      <WordEditor
                        key={word.id}
                        word={word}
                        onDone={(text) => finishEditing(index, text)}
                      />
                    );
                  }
                  const selected = range !== null && index >= range[0] && index <= range[1];
                  const mark = marks.get(word.id);
                  return (
                    <span key={word.id}>
                      <span
                        data-word={index}
                        ref={(element) => {
                          spans.current[index] = element;
                        }}
                        data-mark={mark}
                        title={
                          word.confidence < LOW_CONFIDENCE
                            ? t("transcript.lowConfidence", { percent: word.confidence })
                            : mark === "highlight" || mark === "impact"
                              ? t(`transcript.marked.${mark}`)
                              : undefined
                        }
                        className={cn(
                          "cursor-pointer rounded-sm px-px data-[current=true]:bg-accent/30",
                          selected && "bg-accent/50",
                          word.removed && "text-muted line-through",
                          word.suggestion !== null && !word.removed && "bg-warning/20",
                          word.confidence < LOW_CONFIDENCE && "underline decoration-dotted",
                          mark === "highlight" && "font-semibold text-accent",
                          mark === "impact" && "font-bold text-success",
                        )}
                      >
                        {word.text}
                      </span>{" "}
                    </span>
                  );
                })}
              </p>
            ))}
          </div>
          <p className="text-xs text-muted">{t("transcript.hint")}</p>
          <Replace assetId={asset.id} />
        </>
      )}
    </section>
  );
}
