// Edits of the subtitle blocks, as word ids per line: what
// `edit_caption_blocks` receives. Pure functions, so they are tested alone.
import type { BlockEditView, CaptionBlockView } from "@/lib/types";

export type Lines = number[][];

export function linesOf(block: CaptionBlockView): Lines {
  return block.lines.map((line) => line.map((word) => word.id));
}

/** An edit; a block deleted from the timeline stays hidden when edited here. */
function edit(lines: Lines, style: string | null, hidden = false): BlockEditView {
  const kept = lines.filter((line) => line.length > 0);
  return hidden ? { lines: kept, style, hidden } : { lines: kept, style };
}

/** The block as it is, pinned. */
export function pin(block: CaptionBlockView): BlockEditView[] {
  return [edit(linesOf(block), block.style, block.hidden)];
}

/**
 * Two blocks: the words before `wordId`, and the rest. `null` when the word
 * is the first of the block (nothing to split).
 */
export function splitAt(block: CaptionBlockView, wordId: number): BlockEditView[] | null {
  const lines = linesOf(block);
  const before: Lines = [];
  const after: Lines = [];
  let found = false;
  for (const line of lines) {
    const index = line.indexOf(wordId);
    if (found) after.push(line);
    else if (index < 0) before.push(line);
    else {
      found = true;
      before.push(line.slice(0, index));
      after.push(line.slice(index));
    }
  }
  if (!found || before.every((line) => line.length === 0)) return null;
  return [edit(before, block.style, block.hidden), edit(after, block.style, block.hidden)];
}

/**
 * A line starts at `wordId`; when one already does, it joins the line
 * above instead. `null` when the word is the first of the block.
 */
export function toggleBreakAt(block: CaptionBlockView, wordId: number): BlockEditView[] | null {
  const lines = linesOf(block);
  const at = lines.findIndex((line) => line.includes(wordId));
  if (at < 0) return null;
  const line = lines[at] ?? [];
  const index = line.indexOf(wordId);
  if (index === 0) {
    if (at === 0) return null;
    const joined = [...(lines[at - 1] ?? []), ...line];
    return [
      edit([...lines.slice(0, at - 1), joined, ...lines.slice(at + 1)], block.style, block.hidden),
    ];
  }
  return [
    edit(
      [...lines.slice(0, at), line.slice(0, index), line.slice(index), ...lines.slice(at + 1)],
      block.style,
      block.hidden,
    ),
  ];
}

/** One block with the words of both: the last line of `first` goes on with the first of `second`. */
export function merge(first: CaptionBlockView, second: CaptionBlockView): BlockEditView[] {
  const a = linesOf(first);
  const b = linesOf(second);
  const lines = [...a.slice(0, -1), [...(a[a.length - 1] ?? []), ...(b[0] ?? [])], ...b.slice(1)];
  return [edit(lines, first.style, first.hidden)];
}

/** The block pinned with a style of its own, or the template's when `style` is null. */
export function restyle(block: CaptionBlockView, style: string | null): BlockEditView[] {
  return [edit(linesOf(block), style, block.hidden)];
}
