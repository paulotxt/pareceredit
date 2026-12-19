"""Summary of the A/B of the music after a jump (ADR 0031, items 20 and 21),
over the metrics that `scripts/s17-ab.sh` keeps per run in logs/.

The change stays only if, in every run after: S17-A4 passes (95 % of the
jumps), the guard of ADR 0028 passes and the passages and jumps of S14-A2
pass; the guard passes in every run before too; and the misses outside the
jumps, summed over the 3 runs after, are not more than over the 3 before.

  python scripts/s17-ab.py
"""
import glob
import json


def runs(side):
    found = []
    for path in sorted(glob.glob(f"logs/s17-ab-{side}-[0-9]-metricas.json")):
        metrics = {m["id"]: m for m in json.load(open(path, encoding="utf-8"))["metrics"]}
        found.append((path, metrics))
    return found


def main():
    sides = {side: runs(side) for side in ("antes", "depois")}
    for side, found in sides.items():
        for path, m in found:
            print(
                side,
                path,
                f"pulo {m['S17-A4']['value']:.0f} {m['S17-A4']['unit']} ({m['S17-A4']['pass']})",
                f"fora {m['S17-A4-fora']['value']:.0f}",
                f"guarda {m['S17-A4-guarda']['pass']}",
                f"passagens {m['S17-A4-passagens']['pass']}",
                f"pulos {m['S17-A4-pulos']['pass']}",
            )
    before, after = sides["antes"], sides["depois"]
    if len(before) < 3 or len(after) < 3:
        print(f"incomplete: {len(before)} runs before, {len(after)} after")
        return
    outside = [sum(m["S17-A4-fora"]["value"] for _, m in s) for s in (before, after)]
    keeps = (
        all(m[k]["pass"] for _, m in after for k in ("S17-A4", "S17-A4-guarda", "S17-A4-passagens", "S17-A4-pulos"))
        and all(m["S17-A4-guarda"]["pass"] for _, m in before)
        and outside[1] <= outside[0]
    )
    print(json.dumps({"outsideBefore": outside[0], "outsideAfter": outside[1], "keeps": keeps}))


if __name__ == "__main__":
    main()
