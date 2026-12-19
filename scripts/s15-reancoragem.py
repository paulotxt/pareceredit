"""Sprint 15, S15-T06 (ADR 0029, items 11 and 20): the A/B of the music of
the sequence put back on the first frame more than one frame off.

For each run of the `passagens` group (the report of the probe with the
standby, `logs/s14-sonda-projeto-com-espera.json`, copied per run), the
music samples as S14-A4 counts them (settled samples, within 1/30 s), the
misses split by kind:

- on a jump frame: the frame expected on screen more than 2 ms before its
  own callback (ADR 0028, cause 1), which the change leaves alone;
- outside the jump frames: the ones the change is about (cause 3).

Then the guard of the ressalva (ADR 0028), as `scripts/s14-a4-analise.py`
counts it. Usage:

  python scripts/s15-reancoragem.py antes: logs/s15-ab-antes-*.json depois: logs/s15-ab-depois-*.json
"""
import importlib.util
import json
import pathlib
import statistics
import sys

FRAME = 1 / 30
JUMP_MS = -2.0

spec = importlib.util.spec_from_file_location(
    "analise", pathlib.Path(__file__).with_name("s14-a4-analise.py")
)
analise = importlib.util.module_from_spec(spec)
# The other script analyses its arguments when loaded: it is given none.
arguments, sys.argv = sys.argv, sys.argv[:1]
spec.loader.exec_module(analise)
sys.argv = arguments


def run(path):
    report = json.load(open(path, encoding="utf-8"))
    total = inside = on_jump = outside = 0
    for sample in report["samples"]:
        if not sample.get("settled"):
            continue
        display = sample.get("displayTime")
        callback = sample.get("callbackTime")
        jump = display is not None and callback is not None and display - callback < JUMP_MS
        for delta in sample.get("music") or []:
            total += 1
            if delta is not None and abs(delta) <= FRAME:
                inside += 1
            elif jump:
                on_jump += 1
            else:
                outside += 1
    failing, worst, median = analise.guard(report)
    passes = not failing
    return {
        "music": f"{inside}/{total}",
        "inside": inside,
        "total": total,
        "missesOnJump": on_jump,
        "missesOutside": outside,
        "guard": passes,
        "guardFailing": failing,
        "worstMs": round(worst, 1),
        "worstMedianMs": round(median, 1),
    }


def main(arguments):
    sides = {}
    side = None
    for argument in arguments:
        if argument.endswith(":"):
            side = argument[:-1]
            sides[side] = []
        elif side is not None:
            sides[side].append(argument)
    summary = {}
    for name, paths in sides.items():
        runs = [run(path) for path in paths]
        for path, found in zip(paths, runs):
            print(name, pathlib.Path(path).name, json.dumps(found, ensure_ascii=False))
        summary[name] = {
            "runs": len(runs),
            "guardEveryRun": all(found["guard"] for found in runs),
            "musicInside": [found["inside"] for found in runs],
            "missesOutsideMean": statistics.mean(found["missesOutside"] for found in runs),
            "missesOnJumpMean": statistics.mean(found["missesOnJump"] for found in runs),
        }
    print(json.dumps(summary, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main(sys.argv[1:])
