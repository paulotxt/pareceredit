/**
 * Every keyboard shortcut of the app, in one table (ADR 0023, item 20).
 *
 * The table feeds the "Atalhos de teclado" dialog, and the tests check it
 * against the key handlers of each panel, against `docs/usuario/atalhos.md`
 * and against itself: one key does one thing in one place.
 */

/** Where a shortcut works. The text of each place is `shortcuts.scope.<id>`. */
export type ShortcutScope = "player" | "timeline" | "edit" | "anywhere" | "review" | "transcript";

/** The rows of the table. */
export type ShortcutId =
  | "playPause"
  | "forward"
  | "backward"
  | "stop"
  | "marks"
  | "cutMarked"
  | "unmark"
  | "frame"
  | "second"
  | "zoom"
  | "deleteItem"
  | "unselect"
  | "markDrag"
  | "freeDrag"
  | "split"
  | "magnet"
  | "scrub"
  | "wheel"
  | "menu"
  | "undo"
  | "redo"
  | "export"
  | "palette"
  | "decide"
  | "walk"
  | "seekItem"
  | "deleteWords"
  | "confirmWord"
  | "cancelText";

/**
 * One row of the table. Its text is `shortcuts.items.<id>`, and the keys as
 * the user reads them (the first column of the guide) are `shortcuts.keys.<id>`.
 */
export interface Shortcut {
  id: ShortcutId;
  scope: ShortcutScope;
  /**
   * The keys as the handlers read them (`KeyboardEvent.key`, letters in
   * lower case), with the modifiers first: `Ctrl+Shift+z`. A pointer gesture
   * has no key and is left out of the clash check.
   */
  keys: readonly string[];
}

export const SHORTCUTS: readonly Shortcut[] = [
  { id: "playPause", scope: "player", keys: [" "] },
  { id: "forward", scope: "player", keys: ["l"] },
  { id: "backward", scope: "player", keys: ["j"] },
  { id: "stop", scope: "player", keys: ["k"] },
  { id: "marks", scope: "player", keys: ["i", "o"] },
  { id: "cutMarked", scope: "player", keys: ["Delete", "Backspace"] },
  { id: "unmark", scope: "player", keys: ["Escape"] },
  { id: "frame", scope: "player", keys: ["ArrowLeft", "ArrowRight"] },
  {
    id: "second",
    scope: "player",
    keys: ["Shift+ArrowLeft", "Shift+ArrowRight"],
  },
  { id: "zoom", scope: "timeline", keys: ["+", "=", "-"] },
  { id: "deleteItem", scope: "timeline", keys: ["Delete", "Backspace"] },
  { id: "unselect", scope: "timeline", keys: ["Escape"] },
  { id: "markDrag", scope: "timeline", keys: [] },
  { id: "freeDrag", scope: "timeline", keys: [] },
  { id: "split", scope: "timeline", keys: ["s", "Ctrl+b"] },
  { id: "magnet", scope: "timeline", keys: ["n"] },
  { id: "scrub", scope: "timeline", keys: [] },
  { id: "wheel", scope: "timeline", keys: [] },
  { id: "menu", scope: "timeline", keys: [] },
  { id: "undo", scope: "edit", keys: ["Ctrl+z"] },
  { id: "redo", scope: "edit", keys: ["Ctrl+Shift+z", "Ctrl+y"] },
  { id: "export", scope: "edit", keys: ["Ctrl+e"] },
  { id: "palette", scope: "anywhere", keys: ["Ctrl+k"] },
  { id: "decide", scope: "review", keys: ["a", "r"] },
  { id: "walk", scope: "review", keys: ["ArrowUp", "ArrowDown"] },
  { id: "seekItem", scope: "review", keys: ["Enter"] },
  { id: "deleteWords", scope: "transcript", keys: ["Delete", "Backspace"] },
  { id: "confirmWord", scope: "transcript", keys: ["Enter"] },
  { id: "cancelText", scope: "transcript", keys: ["Escape"] },
];

/** The places in the order the dialog shows them. */
export const SHORTCUT_SCOPES: readonly ShortcutScope[] = [
  "anywhere",
  "edit",
  "player",
  "timeline",
  "review",
  "transcript",
];
