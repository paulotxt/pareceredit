"""Sprint 14, S14-A4: the samples of the voice and of the music, counted as
the metric counts them (`xtask/src/sprint14.rs`, `sound_shares`): every
settled sample counts; a paused sound (`null`) is a miss; within one frame
is |delta| <= 1/30 s. Per run: totals, clips under 95 %, misses by fps and
by kind (paused or out of range), and the medians by fps. Usage:

  python scripts/s14-a4-analise.py logs/s14-a4-r1.json [...]
"""
import json
import statistics
import sys
from collections import defaultdict

FRAME = 1 / 30


def analyse(path):
    report = json.load(open(path, encoding="utf-8"))
    fps = {index: clip["fps"] for index, clip in enumerate(report["clips"])}
    counts = {kind: defaultdict(lambda: [0, 0]) for kind in ("voice", "music")}
    misses = {kind: defaultdict(lambda: [0, 0]) for kind in ("voice", "music")}
    deltas = {kind: defaultdict(list) for kind in ("voice", "music")}
    for sample in report["samples"]:
        if not sample["settled"]:
            continue
        clip = sample["clip"]
        values = {"voice": [sample["voice"]], "music": sample["music"]}
        for kind, found in values.items():
            for delta in found:
                counts[kind][clip][0] += 1
                if delta is None:
                    misses[kind][fps[clip]][0] += 1
                elif abs(delta) > FRAME:
                    misses[kind][fps[clip]][1] += 1
                else:
                    counts[kind][clip][1] += 1
                if delta is not None:
                    deltas[kind][fps[clip]].append(delta * 1000)
    name = path.replace("\\", "/").split("/")[-1]
    for kind in ("voice", "music"):
        total = sum(count for count, _ in counts[kind].values())
        good = sum(ok for _, ok in counts[kind].values())
        under = sorted(
            (clip, fps[clip], ok, count)
            for clip, (count, ok) in counts[kind].items()
            if count and ok / count < 0.95
        )
        medians = {rate: round(statistics.median(values), 1) for rate, values in deltas[kind].items()}
        print(
            f"{name} {kind}: {good}/{total}; clips under 95 %: {len(under)} "
            f"{[(clip, rate, f'{ok}/{count}') for clip, rate, ok, count in under]}; "
            f"misses by fps [paused, out of range]: {dict(misses[kind])}; medians ms: {medians}"
        )


for argument in sys.argv[1:]:
    analyse(argument)
