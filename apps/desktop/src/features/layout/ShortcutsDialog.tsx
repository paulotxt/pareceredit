import { X } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { SHORTCUT_SCOPES, SHORTCUTS } from "@/lib/shortcuts";

/**
 * Every keyboard shortcut, by place, from the table the tests check against
 * the handlers (ADR 0023, item 20). Opened from the command palette.
 */
export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();

  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      // The player's Esc (unmark) stays out of it.
      event.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 pt-16"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcuts-title"
        className="flex max-h-[80vh] w-[36rem] flex-col overflow-hidden rounded-lg border border-border bg-surface"
      >
        <header className="flex items-center justify-between border-b border-border px-4 py-3">
          <h2 id="shortcuts-title" className="text-sm font-semibold">
            {t("shortcuts.title")}
          </h2>
          <button
            type="button"
            autoFocus
            onClick={onClose}
            aria-label={t("shortcuts.close")}
            className="rounded p-1 text-muted hover:bg-border/40 hover:text-foreground"
          >
            <X className="size-4" aria-hidden />
          </button>
        </header>
        <div className="overflow-y-auto px-4 py-3">
          {SHORTCUT_SCOPES.map((scope) => (
            <section key={scope} className="mb-4 last:mb-0">
              <h3 className="mb-1 text-xs font-medium uppercase tracking-wide text-muted">
                {t(`shortcuts.scope.${scope}`)}
              </h3>
              <dl className="grid grid-cols-[12rem_1fr] gap-x-3 gap-y-1 text-sm">
                {SHORTCUTS.filter((shortcut) => shortcut.scope === scope).map((shortcut) => (
                  <div key={shortcut.id} className="contents">
                    <dt>
                      <kbd className="rounded border border-border px-1.5 py-0.5 font-mono text-xs">
                        {t(`shortcuts.keys.${shortcut.id}`)}
                      </kbd>
                    </dt>
                    <dd className="text-muted">{t(`shortcuts.items.${shortcut.id}`)}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
          <p className="mt-3 text-xs text-muted">{t("shortcuts.typing")}</p>
        </div>
      </div>
    </div>
  );
}
