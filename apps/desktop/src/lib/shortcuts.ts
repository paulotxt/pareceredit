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

/** One row of the table. Its text is `shortcuts.items.<id>`. */
export interface Shortcut {
  id: ShortcutId;
  scope: ShortcutScope;
  /** How the keys are written for the user (the first column of the guide). */
  label: string;
  /**
   * The keys as the handlers read them (`KeyboardEvent.key`, letters in
   * lower case), with the modifiers first: `Ctrl+Shift+z`. A pointer gesture
   * has no key and is left out of the clash check.
   */
  keys: readonly string[];
}

export const SHORTCUTS: readonly Shortcut[] = [
  { id: "playPause", scope: "player", label: "Espaço", keys: [" "] },
  { id: "forward", scope: "player", label: "L", keys: ["l"] },
  { id: "backward", scope: "player", label: "J", keys: ["j"] },
  { id: "stop", scope: "player", label: "K", keys: ["k"] },
  { id: "marks", scope: "player", label: "I e O", keys: ["i", "o"] },
  { id: "cutMarked", scope: "player", label: "Delete", keys: ["Delete", "Backspace"] },
  { id: "unmark", scope: "player", label: "Esc", keys: ["Escape"] },
  { id: "frame", scope: "player", label: "← e →", keys: ["ArrowLeft", "ArrowRight"] },
  {
    id: "second",
    scope: "player",
    label: "Shift+← e Shift+→",
    keys: ["Shift+ArrowLeft", "Shift+ArrowRight"],
  },
  { id: "zoom", scope: "timeline", label: "+ e -", keys: ["+", "=", "-"] },
  { id: "deleteItem", scope: "timeline", label: "Delete", keys: ["Delete", "Backspace"] },
  { id: "unselect", scope: "timeline", label: "Esc", keys: ["Escape"] },
  { id: "markDrag", scope: "timeline", label: "Shift + arrastar", keys: [] },
  { id: "freeDrag", scope: "timeline", label: "Alt + arrastar", keys: [] },
  { id: "undo", scope: "edit", label: "Ctrl+Z", keys: ["Ctrl+z"] },
  { id: "redo", scope: "edit", label: "Ctrl+Shift+Z ou Ctrl+Y", keys: ["Ctrl+Shift+z", "Ctrl+y"] },
  { id: "export", scope: "edit", label: "Ctrl+E", keys: ["Ctrl+e"] },
  { id: "palette", scope: "anywhere", label: "Ctrl+K", keys: ["Ctrl+k"] },
  { id: "decide", scope: "review", label: "A e R", keys: ["a", "r"] },
  { id: "walk", scope: "review", label: "↑ e ↓", keys: ["ArrowUp", "ArrowDown"] },
  { id: "seekItem", scope: "review", label: "Enter", keys: ["Enter"] },
  { id: "deleteWords", scope: "transcript", label: "Delete", keys: ["Delete", "Backspace"] },
  { id: "confirmWord", scope: "transcript", label: "Enter", keys: ["Enter"] },
  { id: "cancelText", scope: "transcript", label: "Esc", keys: ["Escape"] },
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
