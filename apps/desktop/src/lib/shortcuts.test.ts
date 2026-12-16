import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import i18n from "@/i18n";

import { SHORTCUTS, SHORTCUT_SCOPES, type ShortcutScope } from "./shortcuts";

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), "utf8");

const keysOf = (scope: ShortcutScope): Set<string> =>
  new Set(
    SHORTCUTS.filter((shortcut) => shortcut.scope === scope).flatMap((shortcut) =>
      shortcut.keys.map((key) => key.toLowerCase()),
    ),
  );

/** The keys a handler compares `event.key` (or its lower case) with. */
const handled = (source: string, pattern: RegExp): string[] => [
  ...new Set([...source.matchAll(pattern)].map((match) => match[1] ?? "")),
];
/** `switch (event.key) { case "k": ... }`, the player's form. */
const CASES = /case "([^"]+)":/g;
/** `event.key === "Delete"` or `key === "a"`, the panels' form. */
const COMPARISONS = /\bkey [!=]== "([^"]+)"/g;
/**
 * Enter and Esc confirm and cancel a field being edited in a list: the
 * dialog and the guide say so once, for every field.
 */
const FIELD_KEYS = new Set(["enter", "escape"]);

describe("the table of keyboard shortcuts", () => {
  it("gives each key one meaning in each place", () => {
    for (const scope of SHORTCUT_SCOPES) {
      const keys = SHORTCUTS.filter((shortcut) => shortcut.scope === scope).flatMap(
        (shortcut) => shortcut.keys,
      );
      expect(new Set(keys).size, scope).toBe(keys.length);
    }
    // Ctrl shortcuts work from every screen: none may repeat anywhere.
    const global = SHORTCUTS.flatMap((shortcut) => shortcut.keys).filter((key) =>
      key.startsWith("Ctrl+"),
    );
    expect(new Set(global).size).toBe(global.length);
    expect(new Set(SHORTCUTS.map((shortcut) => shortcut.id)).size).toBe(SHORTCUTS.length);
  });

  it("lists every key the handlers react to", () => {
    const same = (key: string): string[] => [key];
    const places: [string, RegExp, ShortcutScope[], (key: string) => string[]][] = [
      ["../features/player/Player.tsx", CASES, ["player"], same],
      // The timeline reads keys alone and with Ctrl (Ctrl+B).
      [
        "../features/timeline/Timeline.tsx",
        COMPARISONS,
        ["timeline"],
        (key) => [key, `Ctrl+${key}`],
      ],
      [
        "../features/layout/AppShell.tsx",
        COMPARISONS,
        ["anywhere", "edit"],
        (key) => [`Ctrl+${key}`],
      ],
      ["../features/cuts/CutsPanel.tsx", COMPARISONS, ["review"], same],
      ["../features/review/ReviewQueue.tsx", COMPARISONS, ["review"], same],
      ["../features/transcript/TranscriptPanel.tsx", COMPARISONS, ["transcript"], same],
    ];
    for (const [file, pattern, scopes, written] of places) {
      const table = new Set(scopes.flatMap((scope) => [...keysOf(scope)]));
      const keys = handled(read(file), pattern);
      expect(keys.length, file).toBeGreaterThan(0);
      for (const key of keys) {
        const known =
          written(key).some((form) => table.has(form.toLowerCase())) ||
          FIELD_KEYS.has(key.toLowerCase());
        expect(known, `${file}: "${key}"`).toBe(true);
      }
    }
  });

  it("matches the user guide row by row", () => {
    const rows = read("../../../../docs/usuario/atalhos.md")
      .split(/\r?\n/)
      .filter((line) => line.startsWith("| `"))
      .map((line) => line.split("|").map((cell) => cell.trim()));
    expect(rows).toHaveLength(SHORTCUTS.length);
    rows.forEach((row, index) => {
      const shortcut = SHORTCUTS[index];
      expect(shortcut).toBeDefined();
      if (shortcut === undefined) return;
      expect((row[1] ?? "").replaceAll("`", "")).toBe(i18n.t(`shortcuts.keys.${shortcut.id}`));
      expect(row[2] ?? "").toMatch(new RegExp(`^${i18n.t(`shortcuts.scope.${shortcut.scope}`)}`));
    });
  });

  it("has a text for every row and every place", () => {
    for (const shortcut of SHORTCUTS) {
      expect(i18n.exists(`shortcuts.items.${shortcut.id}`), shortcut.id).toBe(true);
      expect(i18n.exists(`shortcuts.keys.${shortcut.id}`), shortcut.id).toBe(true);
    }
    for (const scope of SHORTCUT_SCOPES) {
      expect(i18n.exists(`shortcuts.scope.${scope}`), scope).toBe(true);
    }
  });
});
