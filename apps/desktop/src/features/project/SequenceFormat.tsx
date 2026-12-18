import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import type { SequenceFormatView } from "@/bindings";
import { Button } from "@/components/ui/button";
import { FRAME_RATES, formatRate } from "@/features/export/ExportDialog";
import { chooseSequenceFormat, fetchSequenceFormat } from "@/lib/backend";

const FIELD = "h-8 w-full rounded-sm border border-border bg-background px-2 text-sm";

/** The rates offered, with the one of the format when it is not among them. */
function ratesWith(format: SequenceFormatView): (readonly [number, number])[] {
  const own = [format.rateNum, format.rateDen] as const;
  const known = FRAME_RATES.some(([num, den]) => num * own[1] === den * own[0]);
  return known ? [...FRAME_RATES] : [own, ...FRAME_RATES];
}

/**
 * The format of the sequence (ADR 0025, item 11): it comes from the first
 * clip, and can be chosen here. Shown only while the project has a sequence.
 */
export function SequenceFormat() {
  const { t } = useTranslation();
  const [format, setFormat] = useState<SequenceFormatView | null>(null);
  const [width, setWidth] = useState(0);
  const [height, setHeight] = useState(0);
  const [rate, setRate] = useState("0");

  const show = (loaded: SequenceFormatView | null): void => {
    setFormat(loaded);
    if (loaded === null) return;
    setWidth(loaded.width);
    setHeight(loaded.height);
    const index = ratesWith(loaded).findIndex(
      ([num, den]) => num * loaded.rateDen === den * loaded.rateNum,
    );
    setRate(String(Math.max(0, index)));
  };

  useEffect(() => {
    let alive = true;
    void fetchSequenceFormat().then((loaded) => {
      if (alive) show(loaded);
    });
    return () => {
      alive = false;
    };
  }, []);

  if (format === null) return null;
  const rates = ratesWith(format);
  const pair = rates[Number(rate)] ?? rates[0] ?? [30, 1];
  // As the Rust side takes them: even sides, as 4:2:0 picture needs.
  const side = (value: number): boolean =>
    Number.isInteger(value) && value % 2 === 0 && value >= 2 && value <= 8192;
  const valid = side(width) && side(height);
  const changed =
    width !== format.width ||
    height !== format.height ||
    pair[0] * format.rateDen !== pair[1] * format.rateNum;

  const apply = (event: FormEvent): void => {
    event.preventDefault();
    void chooseSequenceFormat({
      width: Math.round(width),
      height: Math.round(height),
      rateNum: pair[0],
      rateDen: pair[1],
      chosen: true,
    }).then((chosen) => {
      if (chosen !== undefined) show(chosen);
    });
  };

  return (
    <form
      className="flex flex-col gap-2 text-sm"
      aria-label={t("projectSettings.sequence.title")}
      onSubmit={apply}
    >
      <span className="text-muted">{t("projectSettings.sequence.title")}</span>
      <p>
        {t("projectSettings.sequence.current", {
          width: format.width,
          height: format.height,
          rate: formatRate([format.rateNum, format.rateDen]),
        })}
        <span className="block text-xs text-muted">
          {format.chosen
            ? t("projectSettings.sequence.chosen")
            : t("projectSettings.sequence.followsFirst")}
        </span>
      </p>
      <div className="grid grid-cols-3 gap-2">
        <label className="flex flex-col gap-1">
          <span className="text-xs text-muted">{t("projectSettings.sequence.width")}</span>
          <input
            type="number"
            min={2}
            max={8192}
            step={2}
            className={FIELD}
            value={width}
            onChange={(event) => setWidth(Number(event.target.value))}
          />
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs text-muted">{t("projectSettings.sequence.height")}</span>
          <input
            type="number"
            min={2}
            max={8192}
            step={2}
            className={FIELD}
            value={height}
            onChange={(event) => setHeight(Number(event.target.value))}
          />
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs text-muted">{t("projectSettings.sequence.rate")}</span>
          <select className={FIELD} value={rate} onChange={(event) => setRate(event.target.value)}>
            {rates.map((option, index) => (
              <option key={formatRate(option)} value={String(index)}>
                {formatRate(option)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <span className="text-xs text-muted">{t("projectSettings.sequence.hint")}</span>
      {!valid && (
        <p role="alert" className="text-xs text-warning">
          {t("projectSettings.sequence.even")}
        </p>
      )}
      <div className="flex justify-end gap-2">
        {format.chosen && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() =>
              void chooseSequenceFormat(null).then((followed) => {
                if (followed !== undefined) show(followed);
              })
            }
          >
            {t("projectSettings.sequence.follow")}
          </Button>
        )}
        <Button type="submit" size="sm" disabled={!changed || !valid}>
          {t("projectSettings.sequence.apply")}
        </Button>
      </div>
    </form>
  );
}
