import { Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

/** One action the palette offers. */
export interface PaletteCommand {
  id: string;
  label: string;
  /** Its shortcut, shown beside it. */
  shortcut?: string;
  run: () => void;
}

/** Lower case and without accents: "acao" finds "Ação". */
function folded(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
}

/** The commands whose label has every word of `query`, in their order. */
export function matching(commands: readonly PaletteCommand[], query: string): PaletteCommand[] {
  const words = folded(query).split(/\s+/).filter(Boolean);
  return commands.filter((command) => {
    const label = folded(command.label);
    return words.every((word) => label.includes(word));
  });
}

/**
 * Ctrl+K (docs/ESPECIFICACAO.md §11): every action of the app that makes
 * sense right now, found by typing. Arrows choose, Enter runs, Esc closes.
 */
export function CommandPalette({
  commands,
  onClose,
}: {
  commands: readonly PaletteCommand[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState(0);
  const found = useMemo(() => matching(commands, query), [commands, query]);
  const list = useRef<HTMLUListElement>(null);
  const current = Math.min(chosen, Math.max(0, found.length - 1));

  useEffect(() => {
    list.current?.children[current]?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const run = (command: PaletteCommand | undefined): void => {
    if (command === undefined) return;
    onClose();
    command.run();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === "ArrowDown") setChosen((current + 1) % Math.max(1, found.length));
    else if (event.key === "ArrowUp")
      setChosen((current - 1 + found.length) % Math.max(1, found.length));
    else if (event.key === "Enter") run(found[current]);
    else if (event.key === "Escape") onClose();
    else return;
    event.preventDefault();
    // The shortcuts of the player and the panels stay out of it.
    event.stopPropagation();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 pt-24"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("palette.title")}
        className="flex w-[32rem] flex-col overflow-hidden rounded-lg border border-border bg-surface"
      >
        <label className="flex items-center gap-2 border-b border-border px-3">
          <Search className="size-4 text-muted" aria-hidden />
          <input
            autoFocus
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={found.length > 0 ? `palette-${found[current]?.id}` : undefined}
            aria-label={t("palette.search")}
            placeholder={t("palette.placeholder")}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setChosen(0);
            }}
            onKeyDown={onKeyDown}
            className="h-11 flex-1 bg-transparent text-sm outline-none"
          />
        </label>
        {found.length === 0 ? (
          <p className="px-3 py-4 text-sm text-muted">{t("palette.empty")}</p>
        ) : (
          <ul
            id="palette-list"
            ref={list}
            role="listbox"
            aria-label={t("palette.title")}
            className="max-h-80 overflow-y-auto py-1"
          >
            {found.map((command, index) => (
              <li
                key={command.id}
                id={`palette-${command.id}`}
                role="option"
                aria-selected={index === current}
                onMouseEnter={() => setChosen(index)}
                onClick={() => run(command)}
                className={
                  "flex cursor-pointer items-center justify-between gap-3 px-3 py-2 text-sm " +
                  (index === current ? "bg-surface-raised" : "")
                }
              >
                <span>{command.label}</span>
                {command.shortcut !== undefined && (
                  <kbd className="font-mono text-xs text-muted">{command.shortcut}</kbd>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
