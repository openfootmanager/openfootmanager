"""Baseline for #1524 (spread of strength within a division) and #1548 (dormant scorelines).

  division_spread.py SPREAD.txt BOARD_FIT_ROWS...

SPREAD.txt holds the rows of `tests/measure_division_spread.rs`, the others those of
`tests/measure_board_fit.rs` (both scopes). Seeds 71 to 82 are kept for acceptance and refused.

Printed as MEASURED: the opening spread per division, the season R² of points on Club OVR, the
match model, goals and draws per division and settlement.

Printed as CALCULATED: what a wider spread would do. The shipped world's opening Club OVRs of
every two-division nation are stretched around their own division's mean, and each division plays
seasons drawn from the engine's fitted match model. A match model alone makes seasons too
predictable, so every club also gets a season-long offset, its size set so that the gate world's
opening gives the residual variance the engine's first seasons really had.

Requires numpy and scipy.
"""

import sys
from collections import defaultdict

import numpy as np

from board_fit import fit_match_model, kick_off_rows, odds, parse, score

ACCEPTANCE_SEEDS = range(71, 83)
TARGETS = (2.1, 2.5, 3.0)
MEASURED_NATIONS = ("ENG", "PT")
SEASONS_PER_TABLE = 40


def refuse_repeated_rows(path, row, seen):
    """Stops at a second row for the same club (or world) and season: two runs are in one file, and
    every figure would count their clubs twice."""
    identity = tuple(row.get(name) for name in ("world", "seed", "season", "club"))
    if identity in seen:
        sys.exit(f"{path}: two rows for {' '.join(filter(None, identity))}: two runs are in one file")
    seen.add(identity)


def spread_rows(path):
    tables, seen, complete = defaultdict(list), set(), set()
    with open(path) as handle:
        for line in handle:
            kind, _, rest = line.strip().partition(" ")
            if kind not in ("DIVISION_CLUB", "DIVISION_WORLD"):
                continue
            row = dict(field.split("=", 1) for field in rest.split(" "))
            if row.get("season", "1") != "1":
                continue
            if kind == "DIVISION_WORLD":
                complete.add((row["world"], int(row["seed"])))
                continue
            refuse_repeated_rows(path, row, seen)
            key = (row["world"], int(row["seed"]), row["nation"], int(row["tier"]))
            tables[key].append((float(row["ovr"]), float(row["reputation"])))
    if not tables:
        sys.exit(f"{path}: no DIVISION_CLUB rows")
    # A world's own row is printed after its last club's.
    cut_short = {(world, seed) for world, seed, _, _ in tables} - complete
    if cut_short:
        sys.exit(f"{path}: openings that stop before their last club: {sorted(cut_short)}")
    return {key: np.array(rows) for key, rows in tables.items()}


def refuse_acceptance_seeds(seeds):
    stray = sorted(set(seeds) & set(ACCEPTANCE_SEEDS))
    if stray:
        sys.exit(f"seeds {stray} are kept for acceptance")


def pooled_sd(tables):
    """The within-table standard deviation, from the tables' mean variance: each table's own clubs
    are all it has, and each table counts the same. `spread_of_tables` in `src/divisions.rs` is the
    same figure."""
    return float(np.sqrt(np.mean([np.var(table) for table in tables])))


def report_opening(tables):
    print("## MEASURED opening spread (within-table SD of full-strength Club OVR)")
    groups = defaultdict(list)
    for (world, _, nation, tier), rows in tables.items():
        groups[world, nation, tier].append(rows)
    for (world, nation, tier), rows in sorted(groups.items()):
        ovr_sds = [np.std(table[:, 0]) for table in rows]
        print(
            f"OPENING {world} {nation} tier {tier} | tables {len(rows)} clubs {len(rows[0])} | "
            f"mean ovr {np.mean([t[:, 0].mean() for t in rows]):.2f} | "
            f"ovr SD {pooled_sd([t[:, 0] for t in rows]):.2f} "
            f"(per seed {min(ovr_sds):.2f}-{max(ovr_sds):.2f}) | "
            f"reputation SD {pooled_sd([t[:, 1] for t in rows]):.0f}"
        )
    for world in ("gate", "shipped"):
        second = {(s, n) for (w, s, n, t) in tables if w == world and t == 2}
        for label, wanted in (("two-division", True), ("one-division", False)):
            chosen = [
                rows[:, 0]
                for (w, s, n, _), rows in tables.items()
                if w == world and ((s, n) in second) == wanted
            ]
            if chosen:
                print(f"OPENING {world} all {label} nations | ovr SD {pooled_sd(chosen):.2f}")


# ------------------------------------------------------------------------------------------------
# Measured seasons
# ------------------------------------------------------------------------------------------------


def season_tables(matches, editions):
    """Each club-edition's points per game and forecast-time Club OVR, by table and settlement."""
    points, mechanisms = defaultdict(list), defaultdict(set)
    for row in matches:
        home, away = score(row)
        table = (row["scope"], row["seed"], row["comp"], row["edition"])
        mechanisms[table].add(row["mechanism"])
        points[table, row["home"]].append(3 if home > away else int(home == away))
        points[table, row["away"]].append(3 if away > home else int(home == away))
    tables = defaultdict(list)
    for row in editions:
        table = (row["scope"], row["seed"], row["comp"], row["edition"])
        played = points.get((table, row["club"]))
        if played and row["partial"] == "false":
            tables[table].append((float(row["ovr"]), np.mean(played), int(row["season"])))
    return {
        table: (np.array(rows), next(iter(mechanisms[table])))
        for table, rows in tables.items()
        if len(mechanisms[table]) == 1 and len(rows) >= 10
    }


def fit_points(tables):
    """Slope, R² and residual variance of points per game on Club OVR, both centred by table."""
    x = np.concatenate([t[:, 0] - t[:, 0].mean() for t in tables])
    y = np.concatenate([t[:, 1] - t[:, 1].mean() for t in tables])
    slope = float((x * y).sum() / (x * x).sum())
    residual = float(np.mean((y - slope * x) ** 2))
    return slope, 1 - residual / float(np.mean(y * y)), residual


def report_seasons(seasons):
    print("\n## MEASURED points per game on Club OVR (gate world)")
    first = min(int(rows[0, 2]) for rows, _ in seasons.values())
    groups = defaultdict(list)
    for (scope, _, comp, _), (rows, mechanism) in seasons.items():
        age = "S1" if int(rows[0, 2]) == first else "S2+"
        groups[scope, mechanism, comp, age].append(rows)
        groups[scope, mechanism, "ALL", age].append(rows)
    for (scope, mechanism, comp, age), tables in sorted(groups.items()):
        slope, r2, residual = fit_points(tables)
        print(
            f"SEASON {scope} {mechanism} {comp} {age} | tables {len(tables)} | "
            f"ovr SD {pooled_sd([t[:, 0] for t in tables]):.2f} | slope {slope:+.3f} | "
            f"R2 {r2:.3f} | residual var {residual:.3f} | "
            f"strongest club most points {titles(tables):.0%}"
        )
    return groups


def report_matches(matches):
    print("\n## MEASURED match model per division and settlement (b, h, nu; SE from the seeds' own fits)")
    groups = defaultdict(list)
    for row, home, away in kick_off_rows(matches):
        entry = (row["seed"], home - away, *score(row))
        groups[row["mechanism"], row["comp"]].append(entry)
        groups[row["mechanism"], "ALL"].append(entry)
    models = {}
    for (mechanism, comp), entries in sorted(groups.items()):
        rows = np.array(entries, dtype=float)
        b, h, nu = fit_match_model(rows[:, 1], rows[:, 2], rows[:, 3])
        models[mechanism, comp] = (b, h, nu)
        by_seed = [rows[rows[:, 0] == seed] for seed in np.unique(rows[:, 0])]
        slopes = [fit_match_model(seed[:, 1], seed[:, 2], seed[:, 3])[0] for seed in by_seed]
        error = np.std(slopes, ddof=1) / np.sqrt(len(slopes)) if len(slopes) > 1 else float("nan")
        home, away = rows[:, 2], rows[:, 3]
        print(
            f"MATCH {mechanism} {comp} | n {len(rows)} | b {b:.4f} (SE {error:.4f}) "
            f"h {h:.3f} nu {nu:.3f} | goals {np.mean(home + away):.3f} "
            f"(home {home.mean():.3f} away {away.mean():.3f}) | home wins {np.mean(home > away):.1%} "
            f"draws {np.mean(home == away):.1%} away wins {np.mean(home < away):.1%}"
        )
    for comp in sorted({comp for _, comp in models}):
        if all((m, comp) in models for m in ("engine", "scoreline")):
            ratio = models["scoreline", comp][0] / models["engine", comp][0]
            pooled = models["scoreline", comp][0] / models["engine", "ALL"][0]
            print(f"RATIO {comp} | scoreline b / engine b {ratio:.2f} | / pooled engine b {pooled:.2f}")
    return models


# ------------------------------------------------------------------------------------------------
# Calculated candidates
# ------------------------------------------------------------------------------------------------


def play_seasons(ovrs, offset_sd, model, rng, seasons=SEASONS_PER_TABLE):
    """Points per game of each club in `seasons` double round robins, one row per season."""
    clubs = len(ovrs)
    strength = ovrs + rng.normal(0, offset_sd, (seasons, clubs))
    gap = strength[:, :, None] - strength[:, None, :]
    win, draw, _ = odds(*model, gap)
    roll = rng.random(gap.shape)
    home_points = np.where(roll < win, 3, np.where(roll < win + draw, 1, 0))
    away_points = np.where(roll < win, 0, np.where(roll < win + draw, 1, 3))
    diagonal = np.arange(clubs)
    home_points[:, diagonal, diagonal] = 0
    away_points[:, diagonal, diagonal] = 0
    return (home_points.sum(axis=2) + away_points.sum(axis=1)) / (2 * (clubs - 1))


def simulated(tables, offset_sd, model, seed):
    rng = np.random.default_rng(seed)
    return [
        np.column_stack([ovrs, ppg])
        for ovrs in tables
        for ppg in play_seasons(ovrs, offset_sd, model, rng)
    ]


def calibrate_offset(tables, model, residual):
    """The season-long offset (rating points) whose seasons leave `residual` variance."""
    low, high = 0.0, 8.0
    for _ in range(14):
        middle = (low + high) / 2
        if fit_points(simulated(tables, middle, model, 1524))[2] < residual:
            low = middle
        else:
            high = middle
    return (low + high) / 2


def titles(tables):
    """How often the strongest club takes the title, level points shared evenly between clubs."""
    share = []
    for table in tables:
        champions = table[:, 1] >= table[:, 1].max() - 1e-9
        share.append(champions[table[:, 0].argmax()] / champions.sum())
    return float(np.mean(share))


def report_candidates(tables, groups, models):
    print("\n## CALCULATED effect of a wider spread (shipped world, two-division nations)")
    model = models["engine", "ALL"]
    measured = groups["everything", "engine", "ALL", "S1"]
    residual = fit_points(measured)[2]
    gate = [
        rows[:, 0]
        for (world, _, nation, _), rows in tables.items()
        if world == "gate" and nation in MEASURED_NATIONS
    ]
    offset = calibrate_offset(gate, model, residual)
    check = simulated(gate, offset, model, 7)
    print(
        f"CHECK gate ENG+PT S1 | offset SD {offset:.2f} | R2 calculated {fit_points(check)[1]:.3f} "
        f"measured {fit_points(measured)[1]:.3f} | slope calculated {fit_points(check)[0]:+.3f} "
        f"measured {fit_points(measured)[0]:+.3f} | strongest wins calculated {titles(check):.0%} "
        f"measured {titles(measured):.0%}"
    )
    pairs = [
        (rows[:, 0], tables[world, seed, nation, 2][:, 0])
        for (world, seed, nation, tier), rows in sorted(tables.items())
        if world == "shipped" and tier == 1 and (world, seed, nation, 2) in tables
    ]
    today = pooled_sd([division for pair in pairs for division in pair])
    for target in (today, *TARGETS):
        stretched = [
            tuple(d.mean() + (d - d.mean()) * target / today for d in pair) for pair in pairs
        ]
        played = simulated([d for pair in stretched for d in pair], offset, model, 11)
        top = simulated([pair[0] for pair in stretched], offset, model, 13)
        above = [int((second > np.median(first)).sum()) for first, second in stretched]
        below = [int((first < np.median(second)).sum()) for first, second in stretched]
        best = [second.max() - first.mean() for first, second in stretched]
        name = "today" if target == today else "candidate"
        print(
            f"CANDIDATE {name} SD {target:.2f} | R2 {fit_points(played)[1]:.3f} | "
            f"strongest club champion {titles(played):.0%} (top divisions {titles(top):.0%}) | "
            f"second-division clubs above the first's median: mean {np.mean(above):.1f} "
            f"max {max(above)} of 20 | first-division clubs below the second's median: "
            f"mean {np.mean(below):.1f} | second's best minus first's mean {np.mean(best):+.2f}"
        )


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    tables = spread_rows(sys.argv[1])
    matches, editions = parse(sys.argv[2:])
    refuse_acceptance_seeds([key[1] for key in tables])
    refuse_acceptance_seeds([row["seed"] for row in matches])
    report_opening(tables)
    groups = report_seasons(season_tables(matches, editions))
    models = report_matches(matches)
    report_candidates(tables, groups, models)


if __name__ == "__main__":
    main()
