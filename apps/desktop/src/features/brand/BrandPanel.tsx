import { Check, ImagePlus, Plus, Save, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AssetBrandView, BrandFileView } from "@/bindings";
import { Button } from "@/components/ui/button";
import { useCaptionTemplatesState } from "@/features/captions/CaptionsPanel";
import { BUILTIN_FAMILIES, parseTemplate } from "@/features/captions/template";
import {
  applyBrandKit,
  createBrandKit,
  deleteBrandKit,
  importBrandFile,
  loadAssetBrand,
  loadBrandKits,
  loadFonts,
  removeBrandFile,
  removeBrandKit,
  saveBrandKit,
  type BrandKit,
} from "@/lib/backend";
import type { AssetView } from "@/lib/types";
import { useAppStore } from "@/store/app";

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";
const COLOURS = ["primary", "secondary", "text", "accent"] as const;
const TEMPLATE_COLOURS = ["text", "outline", "highlight"] as const;

/** `#RRGGBB` of a kit colour (`#RRGGBBAA`), for a colour input. */
export function opaque(colour: string): string {
  return colour.slice(0, 7).toLowerCase();
}

/** A kit colour from a colour input: opaque. */
export function withAlpha(colour: string): string {
  return `${colour.toUpperCase()}FF`;
}

/** The glossary as typed, one term per line, without empty lines. */
export function glossaryFrom(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((term) => term.trim())
    .filter((term) => term !== "");
}

function KitFiles({ kit, onChange }: { kit: BrandKit; onChange: (kit: BrandKit | null) => void }) {
  const { t } = useTranslation();
  const files: { what: BrandFileView; name: string | null }[] = [
    { what: "logo", name: kit.logo?.file ?? null },
    { what: "intro", name: kit.intro },
    { what: "outro", name: kit.outro },
  ];
  return (
    <ul className="flex flex-col gap-1">
      {files.map(({ what, name }) => (
        <li key={what} className="flex items-center gap-2 text-xs">
          <span className="w-24 shrink-0 text-muted">{t(`brand.files.${what}`)}</span>
          <span className="min-w-0 flex-1 truncate">{name ?? t("brand.files.none")}</span>
          <Button
            size="icon"
            variant="ghost"
            className="size-6"
            aria-label={t("brand.files.import", { what: t(`brand.files.${what}`) })}
            onClick={() => void importBrandFile(kit.id, what).then(onChange)}
          >
            <ImagePlus aria-hidden />
          </Button>
          {name !== null && (
            <Button
              size="icon"
              variant="ghost"
              className="size-6"
              aria-label={t("brand.files.remove", { what: t(`brand.files.${what}`) })}
              onClick={() => void removeBrandFile(kit.id, what).then(onChange)}
            >
              <X aria-hidden />
            </Button>
          )}
        </li>
      ))}
    </ul>
  );
}

/** Edits one kit; nothing is written until it is saved. */
function KitEditor({
  kit,
  families,
  templates,
  onSaved,
  onDeleted,
}: {
  kit: BrandKit;
  families: string[];
  templates: { id: string; name: string }[];
  onSaved: (kit: BrandKit) => void;
  onDeleted: () => void;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(kit);
  const [glossary, setGlossary] = useState(kit.glossary.join("\n"));
  const [confirming, setConfirming] = useState(false);
  // Another kit starts from what is saved; the same kit keeps the edits.
  const [shown, setShown] = useState(kit.id);
  if (shown !== kit.id) {
    setShown(kit.id);
    setDraft(kit);
    setGlossary(kit.glossary.join("\n"));
    setConfirming(false);
  }
  const changed =
    JSON.stringify(draft) !== JSON.stringify(kit) || glossary !== kit.glossary.join("\n");
  const save = (): void => {
    void saveBrandKit({ ...draft, glossary: glossaryFrom(glossary) }).then((saved) => {
      if (saved === null) return;
      setDraft(saved);
      setGlossary(saved.glossary.join("\n"));
      onSaved(saved);
    });
  };
  const logo = draft.logo;
  return (
    <div className="flex flex-col gap-3">
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("brand.name")}</span>
        <input
          className={FIELD}
          value={draft.name}
          onChange={(event) => setDraft({ ...draft, name: event.target.value })}
        />
      </label>
      <fieldset className="grid grid-cols-4 gap-2">
        <legend className="mb-1 text-xs text-muted">{t("brand.colours.title")}</legend>
        {COLOURS.map((name) => (
          <label key={name} className="flex flex-col items-center gap-1 text-[10px] text-muted">
            <input
              type="color"
              className="h-7 w-full cursor-pointer rounded-sm border border-border bg-background"
              value={opaque(draft.colours[name])}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  colours: { ...draft.colours, [name]: withAlpha(event.target.value) },
                })
              }
            />
            {t(`brand.colours.${name}`)}
          </label>
        ))}
      </fieldset>
      <div className="grid grid-cols-2 gap-2">
        <label className="flex flex-col gap-1 text-xs">
          <span className="text-muted">{t("brand.template")}</span>
          <select
            className={FIELD}
            value={draft.template.base}
            onChange={(event) =>
              setDraft({ ...draft, template: { ...draft.template, base: event.target.value } })
            }
          >
            {templates.map((template) => (
              <option key={template.id} value={template.id}>
                {template.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs">
          <span className="text-muted">{t("brand.font")}</span>
          <select
            className={FIELD}
            value={draft.template.fontFamily ?? ""}
            onChange={(event) =>
              setDraft({
                ...draft,
                template: {
                  ...draft.template,
                  fontFamily: event.target.value === "" ? null : event.target.value,
                },
              })
            }
          >
            <option value="">{t("brand.fontOfTemplate")}</option>
            {families.map((family) => (
              <option key={family} value={family}>
                {family}
              </option>
            ))}
          </select>
        </label>
      </div>
      <fieldset className="grid grid-cols-3 gap-2">
        <legend className="mb-1 text-xs text-muted">{t("brand.templateColours")}</legend>
        {TEMPLATE_COLOURS.map((name) => {
          const value = draft.template[name];
          return (
            <label key={name} className="flex flex-col gap-1 text-[10px] text-muted">
              <span className="flex items-center gap-1">
                <input
                  type="checkbox"
                  checked={value !== null}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      template: {
                        ...draft.template,
                        [name]: event.target.checked ? draft.colours.accent : null,
                      },
                    })
                  }
                />
                {t(`brand.templateColour.${name}`)}
              </span>
              <input
                type="color"
                disabled={value === null}
                className="h-7 w-full rounded-sm border border-border bg-background disabled:opacity-40"
                value={opaque(value ?? "#000000")}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    template: { ...draft.template, [name]: withAlpha(event.target.value) },
                  })
                }
              />
            </label>
          );
        })}
      </fieldset>
      <KitFiles
        kit={kit}
        onChange={(next) => {
          if (next === null) return;
          // The files are written at once; the other edits stay drafts.
          setDraft((current) => ({
            ...current,
            logo:
              next.logo === null
                ? null
                : current.logo === null
                  ? next.logo
                  : { ...current.logo, file: next.logo.file },
            intro: next.intro,
            outro: next.outro,
          }));
          onSaved(next);
        }}
      />
      {logo !== null && (
        <fieldset className="grid grid-cols-4 gap-2">
          <legend className="mb-1 text-xs text-muted">{t("brand.logo.title")}</legend>
          {(["x", "y", "width", "opacity"] as const).map((name) => (
            <label key={name} className="flex flex-col gap-1 text-[10px] text-muted">
              {t(`brand.logo.${name}`)}
              <input
                type="number"
                min={0}
                max={100}
                step={1}
                className={FIELD}
                value={Math.round((logo[name] ?? 0) * 100)}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    logo: {
                      ...logo,
                      [name]: Math.min(100, Math.max(0, Number(event.target.value))) / 100,
                    },
                  })
                }
              />
            </label>
          ))}
        </fieldset>
      )}
      <div className="flex flex-col gap-1">
        <label className="flex flex-col gap-1 text-xs">
          <span className="text-muted">{t("brand.glossary")}</span>
          <textarea
            rows={4}
            className="rounded-sm border border-border bg-background px-1 py-1 text-xs"
            value={glossary}
            onChange={(event) => setGlossary(event.target.value)}
          />
        </label>
        <span className="text-[10px] text-muted">{t("brand.glossaryHint")}</span>
      </div>
      <div className="flex flex-wrap justify-between gap-2">
        {confirming ? (
          <Button
            size="sm"
            variant="ghost"
            className="text-danger"
            onClick={() =>
              void deleteBrandKit(kit.id).then((done) => {
                if (done) onDeleted();
              })
            }
          >
            <Trash2 aria-hidden />
            {t("brand.confirmDelete", { name: kit.name })}
          </Button>
        ) : (
          <Button size="sm" variant="ghost" onClick={() => setConfirming(true)}>
            <Trash2 aria-hidden />
            {t("brand.delete")}
          </Button>
        )}
        <Button size="sm" variant="primary" disabled={!changed} onClick={save}>
          <Save aria-hidden />
          {t("brand.save")}
        </Button>
      </div>
    </div>
  );
}

/** The [MARCA] tool: the kit applied to the selection and the kits of the app. */
export function BrandPanel({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const fonts = useAppStore((state) => state.fonts);
  const revision = useAppStore((state) => state.edits?.revision ?? null);
  const { templates: json } = useCaptionTemplatesState();
  const [kits, setKits] = useState<BrandKit[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [applied, setApplied] = useState<AssetBrandView | null | undefined>(undefined);
  const [name, setName] = useState("");

  useEffect(() => {
    void loadBrandKits().then((list) => {
      setKits(list ?? []);
      setSelected((current) => current ?? list?.[0]?.id ?? null);
    });
    void loadFonts();
  }, []);
  useEffect(() => {
    let current = true;
    void loadAssetBrand(asset.id).then((brand) => {
      if (current) setApplied(brand);
    });
    return () => {
      current = false;
    };
  }, [asset.id, revision]);

  const templates = useMemo(
    () =>
      (json ?? []).map((text) => {
        const template = parseTemplate(text);
        return { id: template.id, name: template.name };
      }),
    [json],
  );
  const families = useMemo(() => {
    const imported = fonts.flatMap((font) => font.faces.map((face) => face.family));
    return [...new Set([...BUILTIN_FAMILIES, ...imported])];
  }, [fonts]);
  const kit = kits?.find((item) => item.id === selected) ?? null;

  const replace = (next: BrandKit): void => {
    setKits((list) => (list ?? []).map((item) => (item.id === next.id ? next : item)));
  };
  const create = (): void => {
    if (name.trim() === "") return;
    void createBrandKit(name.trim()).then((created) => {
      if (created === null) return;
      setKits((list) =>
        [...(list ?? []), created].sort((a, b) => a.name.localeCompare(b.name, "pt-BR")),
      );
      setSelected(created.id);
      setName("");
    });
  };

  return (
    <section className="flex flex-col gap-4" aria-label={t("brand.title")}>
      <h2 className="text-sm font-semibold">{t("brand.title")}</h2>
      <div className="flex flex-col gap-2 rounded-md border border-border p-2 text-xs">
        {applied === undefined ? (
          <span className="text-muted">{t("brand.loading")}</span>
        ) : applied === null ? (
          <span className="text-muted">{t("brand.noneApplied")}</span>
        ) : (
          <>
            <span>{t("brand.applied", { name: applied.kitName })}</span>
            {applied.missing && (
              <p role="alert" className="text-warning">
                {t("brand.missing")}
              </p>
            )}
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                void removeBrandKit(asset.id).then((brand) => {
                  if (brand !== undefined) setApplied(brand);
                });
              }}
            >
              <X aria-hidden />
              {t("brand.remove")}
            </Button>
          </>
        )}
      </div>
      {kits === null ? (
        <p className="text-sm text-muted">{t("brand.loading")}</p>
      ) : (
        <>
          {kits.length === 0 ? (
            <p className="text-xs text-muted">{t("brand.empty")}</p>
          ) : (
            <div className="flex items-end gap-2">
              <label className="flex flex-1 flex-col gap-1 text-xs">
                <span className="text-muted">{t("brand.kits")}</span>
                <select
                  className={FIELD}
                  value={selected ?? ""}
                  onChange={(event) => setSelected(event.target.value)}
                >
                  {kits.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </label>
              <Button
                size="sm"
                variant="primary"
                disabled={kit === null}
                onClick={() => {
                  if (kit === null) return;
                  void applyBrandKit(asset.id, kit.id).then((brand) => {
                    if (brand !== undefined) setApplied(brand);
                  });
                }}
              >
                <Check aria-hidden />
                {t("brand.apply")}
              </Button>
            </div>
          )}
          <form
            className="flex items-end gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              create();
            }}
          >
            <label className="flex flex-1 flex-col gap-1 text-xs">
              <span className="text-muted">{t("brand.newName")}</span>
              <input
                className={FIELD}
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <Button size="sm" variant="ghost" type="submit" disabled={name.trim() === ""}>
              <Plus aria-hidden />
              {t("brand.create")}
            </Button>
          </form>
          {kit !== null && (
            <KitEditor
              kit={kit}
              families={families}
              templates={templates}
              onSaved={replace}
              onDeleted={() => {
                const rest = kits.filter((item) => item.id !== kit.id);
                setKits(rest);
                setSelected(rest[0]?.id ?? null);
              }}
            />
          )}
        </>
      )}
    </section>
  );
}
