import { FolderOpen, Play, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { AUDIO_PRESETS, DEFAULT_CHAIN, DENOISE_STEPS } from "@/features/audio/AudioPanel";
import { useCaptionTemplates } from "@/features/captions/CaptionsPanel";
import { parseTemplate, templateLabel } from "@/features/captions/template";
import { EXPORT_PRESETS } from "@/features/export/ExportDialog";
import {
  defaultBatchFolder,
  deleteRecipe,
  loadRecipes,
  pickBatchInputs,
  pickFolder,
  reportError,
  saveRecipe,
  startBatch,
} from "@/lib/backend";
import type { RecipeView, RecipesView as Recipes } from "@/lib/types";
import { useAppStore } from "@/store/app";

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";
const INTENSITIES = ["soft", "balanced", "dynamic"] as const;

const EMPTY_RECIPE: RecipeView = {
  name: "",
  cuts: "balanced",
  transcribe: false,
  captions: null,
  audio: DEFAULT_CHAIN,
  export: { preset: "original", frameRate: null, quality: null, bitrateKbps: null },
};

/** The steps of a recipe in a few words. */
function useStepsText(): (recipe: RecipeView) => string {
  const { t } = useTranslation();
  return (recipe) => {
    const steps: string[] = [];
    if (recipe.cuts !== null) steps.push(t(`recipes.steps.cuts.${recipe.cuts as "soft"}`));
    if (recipe.captions !== null) steps.push(t("recipes.steps.captions"));
    else if (recipe.transcribe) steps.push(t("recipes.steps.transcribe"));
    if (recipe.audio !== null)
      steps.push(t(`audio.presets.${recipe.audio.preset as (typeof AUDIO_PRESETS)[number]}`));
    steps.push(t(`export.presets.${recipe.export.preset as (typeof EXPORT_PRESETS)[number]}`));
    return steps.join(" · ");
  };
}

/** Creates or changes a recipe. */
function RecipeForm({
  initial,
  editing,
  onSaved,
  onCancel,
}: {
  initial: RecipeView;
  editing: boolean;
  onSaved: (recipes: Recipes) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const templates = useCaptionTemplates();
  const [recipe, setRecipe] = useState(initial);
  const set = (change: Partial<RecipeView>): void => setRecipe((old) => ({ ...old, ...change }));
  const audio = recipe.audio;
  const templateId = recipe.captions === null ? "none" : parseTemplate(recipe.captions).id;

  return (
    <form
      aria-label={editing ? t("recipes.edit") : t("recipes.new")}
      className="flex flex-col gap-3 rounded-md border border-border p-3"
      onSubmit={(event) => {
        event.preventDefault();
        void saveRecipe(recipe, editing).then((saved) => {
          if (saved !== null) onSaved(saved);
        });
      }}
    >
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("recipes.name")}</span>
        <input
          className={FIELD}
          value={recipe.name}
          maxLength={60}
          required
          readOnly={editing}
          onChange={(event) => set({ name: event.target.value })}
        />
      </label>
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("recipes.cuts")}</span>
        <select
          className={FIELD}
          value={recipe.cuts ?? "none"}
          onChange={(event) =>
            set({ cuts: event.target.value === "none" ? null : event.target.value })
          }
        >
          <option value="none">{t("recipes.none")}</option>
          {INTENSITIES.map((intensity) => (
            <option key={intensity} value={intensity}>
              {t(`recipes.steps.cuts.${intensity}`)}
            </option>
          ))}
        </select>
      </label>
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("recipes.captions")}</span>
        <select
          className={FIELD}
          value={templateId}
          onChange={(event) =>
            set({
              captions:
                event.target.value === "none"
                  ? null
                  : (templates?.find((json) => parseTemplate(json).id === event.target.value) ??
                    null),
            })
          }
        >
          <option value="none">{t("recipes.none")}</option>
          {(templates ?? []).map((json) => {
            const template = parseTemplate(json);
            return (
              <option key={template.id} value={template.id}>
                {templateLabel(template)}
              </option>
            );
          })}
        </select>
      </label>
      <label className="flex items-center gap-2 text-xs">
        <input
          type="checkbox"
          checked={recipe.transcribe || recipe.captions !== null}
          disabled={recipe.captions !== null}
          onChange={(event) => set({ transcribe: event.target.checked })}
        />
        {t("recipes.transcribe")}
      </label>
      <label className="flex items-center gap-2 text-xs">
        <input
          type="checkbox"
          checked={audio !== null}
          onChange={(event) => set({ audio: event.target.checked ? DEFAULT_CHAIN : null })}
        />
        {t("recipes.audio")}
      </label>
      {audio !== null && (
        <div className="grid grid-cols-2 gap-2">
          <select
            aria-label={t("audio.preset")}
            className={FIELD}
            value={audio.preset}
            onChange={(event) => set({ audio: { ...audio, preset: event.target.value } })}
          >
            {AUDIO_PRESETS.map((preset) => (
              <option key={preset} value={preset}>
                {t(`audio.presets.${preset}`)}
              </option>
            ))}
          </select>
          <select
            aria-label={t("audio.denoise")}
            className={FIELD}
            value={audio.denoiseDb}
            onChange={(event) =>
              set({ audio: { ...audio, denoiseDb: Number(event.target.value) } })
            }
          >
            {DENOISE_STEPS.map((step) => (
              <option key={step} value={step}>
                {step === 0 ? t("audio.denoiseOff") : t("audio.denoiseDb", { value: step })}
              </option>
            ))}
          </select>
        </div>
      )}
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("export.preset")}</span>
        <select
          className={FIELD}
          value={recipe.export.preset}
          onChange={(event) => set({ export: { ...recipe.export, preset: event.target.value } })}
        >
          {EXPORT_PRESETS.map((preset) => (
            <option key={preset} value={preset}>
              {t(`export.presets.${preset}`)}
            </option>
          ))}
        </select>
      </label>
      <div className="flex justify-end gap-2">
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t("export.cancel")}
        </Button>
        <Button type="submit" size="sm" variant="primary">
          {t("recipes.save")}
        </Button>
      </div>
    </form>
  );
}

/** Runs a recipe on many files and shows how each one ended. */
function BatchRunner({ recipes }: { recipes: RecipeView[] }) {
  const { t } = useTranslation();
  const [picked, setRecipe] = useState(recipes[0]?.name ?? "");
  // A deleted recipe falls back to the first one.
  const recipe = recipes.some((known) => known.name === picked) ? picked : (recipes[0]?.name ?? "");
  const [inputs, setInputs] = useState<string[]>([]);
  const [output, setOutput] = useState("");
  const [task, setTask] = useState<number | null>(null);
  const files = useAppStore((state) => state.batchFiles).filter((file) => file.task === task);
  const running = useAppStore((state) => (task === null ? null : (state.tasks[task] ?? null)));

  const add = async (folder: boolean): Promise<void> => {
    const picked = await pickBatchInputs(folder);
    if (picked === null || picked.length === 0) return;
    const next = [...inputs, ...picked.filter((path) => !inputs.includes(path))];
    setInputs(next);
    const first = next[0];
    if (output === "" && first !== undefined) {
      try {
        setOutput(await defaultBatchFolder(first));
      } catch (error) {
        reportError(error);
      }
    }
  };

  return (
    <section className="flex flex-col gap-3" aria-label={t("batch.title")}>
      <h2 className="text-sm font-semibold">{t("batch.title")}</h2>
      <label className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("batch.recipe")}</span>
        <select
          className={FIELD}
          value={recipe}
          onChange={(event) => setRecipe(event.target.value)}
        >
          {recipes.map((known) => (
            <option key={known.name} value={known.name}>
              {known.name}
            </option>
          ))}
        </select>
      </label>
      <div className="flex gap-2">
        <Button size="sm" variant="ghost" onClick={() => void add(false)}>
          <Plus aria-hidden />
          {t("batch.addFiles")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void add(true)}>
          <FolderOpen aria-hidden />
          {t("batch.addFolder")}
        </Button>
      </div>
      {inputs.length > 0 && (
        <ul
          className="flex max-h-32 flex-col gap-1 overflow-y-auto text-xs"
          aria-label={t("batch.inputs")}
        >
          {inputs.map((path) => (
            <li key={path} className="flex items-center justify-between gap-2">
              <span className="truncate" title={path}>
                {path}
              </span>
              <button
                type="button"
                className="text-muted hover:text-foreground"
                aria-label={t("batch.remove", { path })}
                onClick={() => setInputs(inputs.filter((other) => other !== path))}
              >
                <Trash2 className="size-3" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-col gap-1 text-xs">
        <span className="text-muted">{t("batch.output")}</span>
        <div className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate" title={output}>
            {output === "" ? t("batch.outputUnset") : output}
          </span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              void pickFolder().then((folder) => {
                if (folder !== null) setOutput(folder);
              })
            }
          >
            {t("batch.change")}
          </Button>
        </div>
      </div>
      <Button
        size="sm"
        variant="primary"
        disabled={
          recipe === "" || inputs.length === 0 || output === "" || running?.status === "running"
        }
        onClick={() =>
          void startBatch(inputs, recipe, output).then((id) => {
            if (id !== null) setTask(id);
          })
        }
      >
        <Play aria-hidden />
        {t("batch.start")}
      </Button>
      {task !== null && (
        <div className="flex flex-col gap-1 text-xs" role="status">
          <span>
            {running?.status === "succeeded"
              ? t("batch.done", { count: files.length })
              : running?.status === "failed"
                ? t("batch.someFailed", { detail: running.error ?? "" })
                : running?.status === "cancelled"
                  ? t("batch.cancelled")
                  : t("batch.running", {
                      done: files.length,
                      total: files[0]?.total ?? "…",
                    })}
          </span>
          <ul className="flex flex-col gap-1" aria-label={t("batch.files")}>
            {files.map((file) => (
              <li key={file.index} className="flex flex-col">
                <span className="truncate" title={file.input}>
                  {t(`batch.status.${file.status as "done"}`)} — {file.input}
                </span>
                {file.failure !== null && (
                  <span className="text-danger">
                    {t(`batch.failure.${file.failure as "other"}`)}
                  </span>
                )}
                {file.error !== null && (
                  <span className="text-xs text-muted">
                    {t("errors.detail", { detail: file.error })}
                  </span>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

/** The Recipes section: saved recipes and the batch that applies one. */
export function RecipesView() {
  const { t } = useTranslation();
  const stepsText = useStepsText();
  const [recipes, setRecipes] = useState<Recipes | null>(null);
  const [form, setForm] = useState<{ initial: RecipeView; editing: boolean } | null>(null);
  // Deleting takes a second click: a recipe is the user's work.
  const [confirming, setConfirming] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    void loadRecipes().then((list) => {
      if (!cancelled) setRecipes(list);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  if (recipes === null) return <p className="text-sm text-muted">{t("start.loading")}</p>;

  return (
    <div className="flex w-full max-w-3xl flex-col gap-6 self-start">
      <section className="flex flex-col gap-3" aria-label={t("recipes.list")}>
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">{t("recipes.list")}</h2>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setForm({ initial: EMPTY_RECIPE, editing: false })}
          >
            <Plus aria-hidden />
            {t("recipes.new")}
          </Button>
        </div>
        {form !== null && (
          <RecipeForm
            key={form.initial.name}
            initial={form.initial}
            editing={form.editing}
            onCancel={() => setForm(null)}
            onSaved={(saved) => {
              setRecipes(saved);
              setForm(null);
            }}
          />
        )}
        {recipes.recipes.length === 0 ? (
          <p className="text-sm text-muted">{t("sections.recipes.empty")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {recipes.recipes.map((recipe) => (
              <li
                key={recipe.name}
                className="flex items-center justify-between gap-2 rounded-md border border-border p-2"
              >
                <div className="flex min-w-0 flex-col">
                  <span className="truncate text-sm">{recipe.name}</span>
                  <span className="truncate text-xs text-muted">{stepsText(recipe)}</span>
                </div>
                <div className="flex shrink-0 gap-1">
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => setForm({ initial: recipe, editing: true })}
                  >
                    {t("recipes.edit")}
                  </Button>
                  {confirming === recipe.name ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      className="text-danger"
                      onClick={() =>
                        void deleteRecipe(recipe.name).then((list) => {
                          setConfirming(null);
                          if (list !== null) setRecipes(list);
                        })
                      }
                    >
                      {t("recipes.confirmDelete", { name: recipe.name })}
                    </Button>
                  ) : (
                    <Button
                      size="icon"
                      variant="ghost"
                      className="size-8"
                      aria-label={t("recipes.delete", { name: recipe.name })}
                      onClick={() => setConfirming(recipe.name)}
                    >
                      <Trash2 aria-hidden />
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
        {recipes.broken.map((problem) => (
          <p key={problem} className="text-xs text-danger" role="alert">
            {t("recipes.broken", { detail: problem })}
          </p>
        ))}
      </section>
      {recipes.recipes.length > 0 && <BatchRunner recipes={recipes.recipes} />}
    </div>
  );
}
