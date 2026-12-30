"""Does a division's strongest club win more often after a change? (#1524)

  division_favourites.py before=ROWS.txt[,ROWS.txt ...] after=ROWS.txt[,ROWS.txt ...]

ROWS.txt holds the rows of `how_far_apart_a_divisions_clubs_stay`
(`tests/measure_division_spread.rs`). Both sides must hold the same worlds, seeds and seasons, or
the comparison is refused; a league table only one of them has, because its season was not over at
one side's rollover, is left out and counted.
"Strongest" is the highest full-strength Club OVR at the start of the season in question. Of clubs
level at the top the one whose id sorts first is taken, on both sides, and such tables are counted.

For each division table: whether the strongest club won the title, where it finished, whether one of
the strongest three won it, and the strongest club's lead over the second and the fourth. The
change is paired by seed: a seed's tables are averaged first, since the clubs of one world are not
independent, and the standard error is taken over seeds.

`calculated title` removes the luck of the results: each table's own ratings, played many times with
the points per rating and the residual fitted to both sides together. If it rises while the measured
title share falls, the ratings are not the reason.

Requires numpy and scipy.
"""

import sys
from collections import defaultdict

import numpy as np

from division_seasons import column, read, strongest_first
from division_spread import fit_points

PLAYED_AGAIN = 4_000
FIGURES = ("title", "finish", "top-three title", "lead over 2nd", "lead over 4th", "calculated title")


def tables_of(paths):
    """The league tables of `paths`, strongest club first, and the seasons they were read from."""
    tables, measured = {}, set()
    for path in paths.split(","):
        _, seasons, worlds = read(path)
        measured |= {(world, seed, season) for world, seed, season, _ in worlds}
        for key, rows in seasons.items():
            rows = [row for row in rows if row["ovr"] != "-" and int(row["games"]) > 0]
            if len(rows) < 10:
                continue
            if key in tables:
                sys.exit(f"{path}: {key} is in two files")
            rows = strongest_first(rows)
            points = column(rows, "points") / column(rows, "games")
            tables[key] = np.column_stack([column(rows, "ovr"), points, column(rows, "position")])
    return tables, measured


def comparable(before, after):
    """The tables both sides have, after refusing sides that did not measure the same seasons."""
    (before, measured_before), (after, measured_after) = before, after
    if measured_before != measured_after:
        sys.exit(f"measured on one side only: {sorted(measured_before ^ measured_after)}")
    shared = set(before) & set(after)
    if not shared:
        sys.exit("no league table is on both sides")
    print(f"tables: before {len(before)}, after {len(after)}, on both sides {len(shared)}")
    return tuple({key: side[key] for key in shared} for side in (before, after))


def figures(table, slope, residual, rng):
    ovr, _, position = table.T
    noise = rng.normal(0, np.sqrt(residual), (PLAYED_AGAIN, len(ovr)))
    champion = (slope * ovr + noise).argmax(axis=1)
    lead = ovr[0] - ovr
    return (position[0] == 1, position[0], position[:3].min() == 1, lead[1], lead[3], (champion == 0).mean())


def report(name, keys, before, after):
    slope, _, residual = fit_points([side[key] for side in (before, after) for key in keys])
    measured = []
    for side in (before, after):
        # The same seed on both sides: the same luck, so the difference is the ratings'.
        rng = np.random.default_rng(1524)
        measured.append(np.array([figures(side[key], slope, residual, rng) for key in keys], dtype=float))
    by_seed = defaultdict(list)
    for index, key in enumerate(keys):
        by_seed[key[1]].append(index)
    seeds = list(by_seed.values())
    seed_means = [np.array([side[rows].mean(axis=0) for rows in seeds]) for side in measured]
    changes = seed_means[1] - seed_means[0]
    errors = changes.std(axis=0, ddof=1) / np.sqrt(len(seeds)) if len(seeds) > 1 else [float("nan")] * len(FIGURES)
    level = [sum(side[key][0, 0] - side[key][1, 0] < 1e-9 for key in keys) for side in (before, after)]
    print(
        f"{name} | tables {len(keys)} seeds {len(seeds)} | "
        f"level at the top: before {level[0]} after {level[1]}"
    )
    for index, figure in enumerate(FIGURES):
        old, new = (side[:, index].mean() for side in seed_means)
        change = changes[:, index].mean()
        print(f"  {figure:17} before {old:7.3f} after {new:7.3f} change {change:+.3f} (SE {errors[index]:.3f})")


def main():
    sides = dict(argument.split("=", 1) for argument in sys.argv[1:] if "=" in argument)
    if set(sides) != {"before", "after"}:
        sys.exit(__doc__)
    before, after = comparable(tables_of(sides["before"]), tables_of(sides["after"]))
    two = {(world, nation) for (world, _, _, nation, tier) in before if tier == 2}
    for world in sorted({key[0] for key in before}):
        for kind in ("two", "one"):
            for ages, name in ((range(1, 2), "S1"), (range(2, 100), "S2+")):
                keys = sorted(
                    key
                    for key in before
                    if key[0] == world and key[2] in ages and ((world, key[3]) in two) == (kind == "two")
                )
                if keys:
                    report(f"FAVOURITE {world} {kind}-division {name}", keys, before, after)


if __name__ == "__main__":
    main()
