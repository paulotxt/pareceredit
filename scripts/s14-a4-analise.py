"""Sprint 14, S14-A4: the samples of the voice and of the music, counted as
the metric counts them (`xtask/src/sprint14.rs`, `sound_shares`): every
settled sample counts; a paused sound (`null`) is a miss; within one frame
is |delta| <= 1/30 s. Per run: totals, clips under 95 %, misses by fps and
by kind (paused or out of range), and the medians by fps. Then the guard
of the ressalva (ADR 0028), as `ressalva_guard` counts it: for each clip
and each sound, the median of its settled samples within 1/30 s and every
one within 2/30 s, with its two controls (the clip with the fewest settled
samples moved 100 ms and 40 ms away from the picture must fail). Usage:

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


def guard(report, shift=None):
    """Returns the clips that fail, the worst sample and the worst median (ms)."""
    sounds = defaultdict(list)
    for sample in report["samples"]:
        if not sample["settled"]:
            continue
        sounds[(sample["clip"], 0)].append(sample["voice"])
        for index, delta in enumerate(sample["music"]):
            sounds[(sample["clip"], index + 1)].append(delta)
    failing, worst, worst_median = [], 0.0, 0.0
    for (clip, _), deltas in sorted(sounds.items()):
        known = sorted(delta for delta in deltas if delta is not None)
        median = known[len(known) // 2] if known else float("inf")
        if shift and shift[0] == clip:
            away = -shift[1] if median < 0 else shift[1]
            known = [delta + away for delta in known]
            median += away
        widest = float("inf") if len(known) < len(deltas) else max((abs(d) for d in known), default=0.0)
        worst, worst_median = max(worst, widest), max(worst_median, abs(median))
        if abs(median) > FRAME or widest > 2 * FRAME:
            if clip not in failing:
                failing.append(clip)
    return failing, worst * 1000, worst_median * 1000


def smallest(report):
    counts = defaultdict(int)
    for sample in report["samples"]:
        if sample["settled"]:
            counts[sample["clip"]] += 1
    return min(sorted(counts), key=lambda clip: counts[clip])


for argument in sys.argv[1:]:
    analyse(argument)
    report = json.load(open(argument, encoding="utf-8"))
    failing, worst, worst_median = guard(report)
    clip = smallest(report)
    control = [bool(guard(report, (clip, by))[0]) for by in (0.1, 0.04)]
    print(
        f"{argument} ressalva: {'passa' if not failing else 'reprova ' + str(failing)}; "
        f"pior amostra {worst:.1f} ms, pior mediana {worst_median:.1f} ms; "
        f"controle no clipe {clip} (100 ms, 40 ms) reprova: {control}"
    )
