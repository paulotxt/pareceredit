import { useEffect, useRef } from "react";

/** One entry of the menu: its text, and the keys that do the same, if any. */
export interface MenuItem {
  id: string;
  label: string;
  keys?: string;
  /** One of a choice, marked when it is the current one. */
  checked?: boolean;
}

/**
 * The menu of the right button on the timeline (ADR 0024, item 16): only
 * what applies where it was opened. Escape, a click outside or picking an
 * entry closes it; the arrow keys walk the entries.
 */
export function TimelineMenu({
  x,
  y,
  label,
  items,
  onPick,
  onClose,
}: {
  x: number;
  y: number;
  label: string;
  items: MenuItem[];
  onPick: (id: string) => void;
  onClose: () => void;
}) {
  const menu = useRef<HTMLDivElement>(null);

  useEffect(() => {
    menu.current?.querySelector<HTMLButtonElement>("button")?.focus();
    const onPointer = (event: PointerEvent): void => {
      if (!(event.target instanceof Node) || !menu.current?.contains(event.target)) onClose();
    };
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [onClose]);

  const walk = (event: React.KeyboardEvent<HTMLDivElement>): void => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const buttons = Array.from(menu.current?.querySelectorAll("button") ?? []);
    const at = buttons.findIndex((button) => button === document.activeElement);
    const next = (at + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length;
    buttons[next]?.focus();
  };

  // Kept inside the window, whatever the corner it was opened in.
  const left = Math.min(x, window.innerWidth - 240);
  const top = Math.min(y, window.innerHeight - 8 - items.length * 30);
  return (
    <div
      ref={menu}
      role="menu"
      aria-label={label}
      onKeyDown={walk}
      className="fixed z-50 min-w-56 rounded-md border border-border bg-surface py-1 text-sm shadow-lg"
      style={{ left: Math.max(0, left), top: Math.max(0, top) }}
    >
      {items.map((item) => (
        <button
          key={item.id}
          type="button"
          role={item.checked === undefined ? "menuitem" : "menuitemradio"}
          aria-checked={item.checked}
          className="flex w-full items-center justify-between gap-4 px-3 py-1.5 text-left hover:bg-border focus-visible:bg-border focus-visible:outline-none"
          onClick={() => {
            onClose();
            onPick(item.id);
          }}
        >
          <span className="flex items-center gap-2">
            {item.checked !== undefined && (
              <span aria-hidden className="w-3 text-accent">
                {item.checked ? "✓" : ""}
              </span>
            )}
            {item.label}
          </span>
          {item.keys !== undefined && <kbd className="text-xs text-muted">{item.keys}</kbd>}
        </button>
      ))}
    </div>
  );
}
