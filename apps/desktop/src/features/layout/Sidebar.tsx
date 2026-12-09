import {
  Clapperboard,
  FolderOpen,
  History,
  House,
  LayoutTemplate,
  Settings,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { cn } from "@/lib/cn";
import { SECTIONS, useUiStore, type Section } from "@/store/ui";

const ICONS: Record<Section, LucideIcon> = {
  home: House,
  projects: FolderOpen,
  media: Clapperboard,
  templates: LayoutTemplate,
  recipes: Sparkles,
  history: History,
  settings: Settings,
};

export function Sidebar() {
  const { t } = useTranslation();
  const section = useUiStore((state) => state.section);
  const setSection = useUiStore((state) => state.setSection);

  return (
    <nav
      aria-label={t("nav.label")}
      className="flex w-56 shrink-0 flex-col gap-1 border-r border-border bg-surface p-3"
    >
      <div className="px-2 pb-3 pt-1 text-sm font-semibold">{t("app.name")}</div>
      {SECTIONS.map((id) => {
        const Icon = ICONS[id];
        const active = id === section;
        return (
          <button
            key={id}
            type="button"
            aria-current={active ? "page" : undefined}
            onClick={() => setSection(id)}
            className={cn(
              "flex h-9 items-center gap-3 rounded-md px-2 text-left text-sm transition-colors duration-150",
              active
                ? "bg-surface-raised text-foreground"
                : "text-muted hover:bg-surface-raised hover:text-foreground",
            )}
          >
            <Icon className={cn("size-4 shrink-0", active && "text-accent")} aria-hidden />
            {t(`nav.${id}`)}
          </button>
        );
      })}
    </nav>
  );
}
