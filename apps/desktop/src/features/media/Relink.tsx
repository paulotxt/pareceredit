import { FileSearch, FolderSearch } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { RelinkOutcome } from "@/bindings";
import { Button } from "@/components/ui/button";
import { relinkAsset, relinkFromFolder } from "@/lib/backend";
import type { AssetView } from "@/lib/types";

/**
 * Ways to find a missing file again (docs/ESPECIFICACAO.md §5): the file
 * itself, or a folder searched for every missing file of the project. Either
 * way the content is checked, so a file is never swapped for another one.
 */
export function Relink({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const [searching, setSearching] = useState(false);
  const [outcome, setOutcome] = useState<RelinkOutcome | null>(null);

  const search = async (): Promise<void> => {
    setSearching(true);
    setOutcome(null);
    try {
      setOutcome(await relinkFromFolder());
    } finally {
      setSearching(false);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-muted">{t("relink.description")}</p>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => void relinkAsset(asset.id)}>
          <FileSearch aria-hidden />
          {t("relink.file")}
        </Button>
        <Button size="sm" disabled={searching} onClick={() => void search()}>
          <FolderSearch aria-hidden />
          {t("relink.folder")}
        </Button>
      </div>
      {searching && (
        <p role="status" className="text-xs text-muted">
          {t("relink.searching")}
        </p>
      )}
      {outcome !== null && (
        <div role="status" className="flex flex-col gap-1 text-xs">
          <p>
            {t("relink.found", { count: outcome.relinked })}{" "}
            {outcome.stillMissing > 0 && t("relink.stillMissing", { count: outcome.stillMissing })}
          </p>
          {outcome.unreadable.length > 0 && (
            <>
              <p className="text-warning">
                {t("relink.unreadable", { count: outcome.unreadable.length })}
              </p>
              <ul className="select-text text-muted">
                {outcome.unreadable.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </>
          )}
        </div>
      )}
    </div>
  );
}
