"""How a division's spread of strength lasts, before and after a change (#1524).

  division_seasons.py LABEL=ROWS.txt [LABEL=ROWS.txt ...]

ROWS.txt holds the rows of `how_far_apart_a_divisions_clubs_stay`
(`tests/measure_division_spread.rs`). Everything printed is measured. A log in which a world did
not finish is refused: its missing seasons would read as a result.

Requires numpy and scipy.
"""

import sys
from collections import defaultdict

import numpy as np

from division_spread import fit_points, pooled_sd, refuse_repeated_rows

CHECKPOINTS = (1, 2, 5, 6, 10, 11)


def read(path):
    clubs, seasons, worlds = defaultdict(list), defaultdict(list), []
    started, finished = set(), set()
    seen = defaultdict(set)
    with open(path) as handle:
        for line in handle:
            kind, _, rest = line.strip().partition(" ")
            if not kind.startswith("DIVISION_"):
                continue
            row = dict(field.split("=", 1) for field in rest.split(" "))
            run = (row["world"], int(row["seed"]))
            if kind == "DIVISION_DONE":
                finished.add(run)
                continue
            if run in finished:
                sys.exit(f"{path}: {run} goes on after it finished: two runs are in one file")
            started.add(run)
            refuse_repeated_rows(path, row, seen[kind])
            season = int(row["season"])
            if kind == "DIVISION_WORLD":
                worlds.append((*run, season, row))
                continue
            table = (*run, season, row["nation"], int(row["tier"]))
            (clubs if kind == "DIVISION_CLUB" else seasons)[table].append(row)
    if not started or started != finished:
        sys.exit(f"{path}: worlds that did not finish: {sorted(started - finished) or 'all'}")
    return clubs, seasons, worlds


def column(rows, name):
    return np.array([float(row[name]) for row in rows if row[name] != "-"])


def strongest_first(rows):
    """`rows` from the highest Club OVR down, level clubs in the order of their ids. The rows arrive in
    the order the season finished, which must not decide who was the favourite."""
    return sorted(rows, key=lambda row: (-round(float(row["ovr"]), 9), row["club"]))


def group_of(tables):
    """`two` or `one` division nation, by (world, nation): a nation keeps its divisions."""
    second = {(world, nation) for (world, _, _, nation, tier) in tables if tier == 2}
    return lambda world, nation: "two" if (world, nation) in second else "one"


def report_clubs(label, clubs):
    kind = group_of(clubs)
    groups = defaultdict(list)
    for (world, seed, season, nation, tier), rows in clubs.items():
        divisions = kind(world, nation)
        for name in (f"{divisions}-division", f"{divisions}-division tier {tier}", nation):
            groups[world, name, season].append((seed, rows))
    for (world, name, season), tables in sorted(groups.items()):
        if season not in CHECKPOINTS or (len(name) <= 3 and season != 1):
            continue
        ovrs = [column(rows, "ovr") for _, rows in tables]
        seeds = sorted({seed for seed, _ in tables})
        by_seed = [pooled_sd([column(r, "ovr") for s, r in tables if s == seed]) for seed in seeds]
        error = np.std(by_seed, ddof=1) / np.sqrt(len(seeds)) if len(seeds) > 1 else float("nan")
        every = [row for _, rows in tables for row in rows]
        print(
            f"CLUBS {label} {world} {name} start of S{season} | tables {len(tables)} | "
            f"ovr SD {pooled_sd(ovrs):.3f} (SE {error:.3f}) mean {np.mean([o.mean() for o in ovrs]):.2f} | "
            f"reputation SD {pooled_sd([column(r, 'reputation') for _, r in tables]):.0f} "
            f"mean {column(every, 'reputation').mean():.0f} | "
            f"cash p10 {np.percentile(column(every, 'cash'), 10):.3e} "
            f"p50 {np.median(column(every, 'cash')):.3e} | "
            f"wages p50 {np.median(column(every, 'wages')):.3e} | "
            f"squad p10 {np.percentile(column(every, 'squad'), 10):.0f} "
            f"p50 {np.median(column(every, 'squad')):.0f} | unrated {sum(r['ovr'] == '-' for r in every)}"
        )


def report_overlap(label, clubs):
    above = defaultdict(list)
    for (world, seed, season, nation, tier), rows in clubs.items():
        lower = clubs.get((world, seed, season, nation, 2))
        if tier == 1 and lower and season in CHECKPOINTS:
            first, second = column(rows, "ovr"), column(lower, "ovr")
            above[world, season].append((second > np.median(first)).sum())
    for (world, season), counts in sorted(above.items()):
        print(
            f"OVERLAP {label} {world} start of S{season} | second-division clubs above the first's "
            f"median: mean {np.mean(counts):.2f} max {max(counts)}"
        )


def report_seasons(label, seasons):
    kind = group_of(seasons)
    groups = defaultdict(list)
    for (world, seed, season, nation, tier), rows in seasons.items():
        rows = [row for row in rows if row["ovr"] != "-" and int(row["games"]) > 0]
        if len(rows) < 10:
            continue
        rows = strongest_first(rows)
        table = np.column_stack(
            [column(rows, "ovr"), column(rows, "points") / column(rows, "games"), column(rows, "position")]
        )
        for age in ("S1" if season == 1 else "S2+", *([f"S{season}"] if season in (5, 10) else [])):
            groups[world, f"{kind(world, nation)}-division", age].append((seed, table))
            groups[world, f"{kind(world, nation)}-division tier {tier}", age].append((seed, table))
    for (world, name, age), seeded in sorted(groups.items()):
        tables = [table for _, table in seeded]
        slope, r2, residual = fit_points(tables)
        # The seasons of one world are not independent: the error is taken over seeds.
        titles = defaultdict(list)
        for seed, table in seeded:
            titles[seed].append(table[0, 2] == 1)
        shares = [np.mean(won) for won in titles.values()]
        error = np.std(shares, ddof=1) / np.sqrt(len(shares)) if len(shares) > 1 else float("nan")
        print(
            f"SEASON {label} {world} {name} {age} | tables {len(tables)} | slope {slope:+.3f} | "
            f"R2 {r2:.3f} | residual var {residual:.3f} | "
            f"strongest club champion {np.mean(shares):.1%} (SE {error:.1%})"
        )


def report_worlds(label, worlds):
    groups = defaultdict(list)
    for world, _, season, row in worlds:
        if season in CHECKPOINTS:
            groups[world, season].append(row)
    shown = ("s", "a", "mean", "wonderkids", "top_fifth_s", "bottom_fifth_s", "free_agents_s", "free_agents_a")
    for (world, season), rows in sorted(groups.items()):
        figures = " ".join(
            f"{name} {column(rows, name).mean():.4f} [{column(rows, name).min():.4f}-{column(rows, name).max():.4f}]"
            for name in shown
        )
        print(f"WORLD {label} {world} start of S{season} | worlds {len(rows)} | {figures}")


def main():
    if len(sys.argv) < 2 or not all("=" in argument for argument in sys.argv[1:]):
        sys.exit(__doc__)
    for argument in sys.argv[1:]:
        label, _, path = argument.partition("=")
        clubs, seasons, worlds = read(path)
        report_clubs(label, clubs)
        report_overlap(label, clubs)
        report_seasons(label, seasons)
        report_worlds(label, worlds)
        print()


if __name__ == "__main__":
    main()
