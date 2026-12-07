"""Fits the board's per-match model and season forecast on the season harness's rows (epic #1526).

The rows come from `tests/measure_board_fit.rs`. Three commands:

  board_fit.py selftest
      Recovers known constants from synthetic matches and seasons, so the fitting code is checked
      before it is trusted on real rows.

  board_fit.py fit OUT.json ROWS...
      Fits on the fitting seeds (21 to 32; any other seed is refused) and writes every constant
      the held-out check needs to OUT.json:
      - b, h, nu: the three-outcome match model, by maximum likelihood on each match's kick-off
        Club OVR gap (the players available that day), pooled over divisions and mechanisms;
      - rho: how much of last season's per-game gap to the forecast carries into this one, in the
        same competition, measured against the OVR-only forecast recomputed with the set of each
        league's settlement (engine or scoreline);
      - sigma: the spread of a season's points around the forecast, scaled to 38 games;
      - for gate G-R, per division, the least-squares coefficients of points per game, centred
        within each table, on (OVR, last residual) and on (OVR, reputation at issue).

  board_fit.py holdout CONSTANTS.json ROWS...
      Checks the constants on the validation seeds (33 to 40; any other seed is refused):
      - G-R: held-out R² of OVR + residual against OVR + reputation, seasons 2 to 5, per division;
        it passes when the first is at least the second minus 0.02 in every division;
      - the match model: mean (points - xP) per division and mechanism, within +-0.05, on the
        kick-off rating and on the issue-time rating;
      - the match model's calibration by rating gap: mean (points - xP) per side, in bands of the
        side's kick-off gap to its opponent, per division and mechanism. A mean over every match
        cannot see a wrong slope, since favourites and underdogs cancel; a band can.

      Pooled or a separate dormant set (the design's rule, made mechanical here before any
      held-out row was read): the pooled constants stand if every band of every division and
      mechanism is within +-0.05 under them. Otherwise the per-mechanism constants (engine, and
      scoreline for dormant matches) are checked the same way, and the DECISION line says which
      set passes. The command exits 1 unless G-R, the match model and one calibration set pass,
      and a gate with no rows to check fails.

  board_fit.py scopes ROWS...
      How a club-edition's league matches were settled: the share of club-editions whose matches
      were all engine, all scoreline, or a mix (a league that changed scope mid-edition), by
      division. Any seed below 41.

Seeds 41 to 50 are refused by both: they are kept for the final confirmation (PR 12).

Requires numpy and scipy.
"""

import json
import math
import os
import sys
import tempfile
from collections import defaultdict

import numpy as np
from scipy.optimize import minimize

FIT_SEEDS = range(21, 33)
HOLDOUT_SEEDS = range(33, 41)
GAMES_REFERENCE = 38
GR_TOLERANCE = 0.02
MATCH_TOLERANCE = 0.05


# ------------------------------------------------------------------------------------------------
# Rows
# ------------------------------------------------------------------------------------------------


def parse(paths):
    matches, editions = [], []
    for path in paths:
        with open(path) as handle:
            for line in handle:
                line = line.strip()
                if line.startswith("BOARD_FIT seed") and "RUN FAILED" in line:
                    sys.exit(f"{path}: a seed's run failed, so the log is incomplete: {line}")
                kind, _, rest = line.partition(" ")
                if kind not in ("BOARD_FIT_MATCH", "BOARD_FIT_EDITION"):
                    continue
                row = dict(field.split("=", 1) for field in rest.split(" "))
                row["seed"] = int(row["seed"])
                row["season"] = int(row["season"])
                row["edition"] = int(row["edition"])
                (matches if kind == "BOARD_FIT_MATCH" else editions).append(row)
    return matches, editions


def rating(value):
    return None if value == "-" else float(value)


def require_seeds(rows, allowed, what, complete=True):
    """The seeds of `rows`, which must all be in `allowed` and, when `complete`, cover it."""
    seen = sorted({row["seed"] for row in rows})
    stray = [seed for seed in seen if seed not in allowed]
    if stray:
        sys.exit(f"{what} reads seeds {allowed.start}-{allowed.stop - 1} only; got {stray}")
    if not seen:
        sys.exit(f"{what}: no rows")
    missing = [seed for seed in allowed if seed not in seen]
    if complete and missing:
        sys.exit(f"{what} needs every seed of {allowed.start}-{allowed.stop - 1}; missing {missing}")
    return seen


# ------------------------------------------------------------------------------------------------
# The match model
# ------------------------------------------------------------------------------------------------


def odds(b, h, nu, gap):
    z = b * gap + h
    total = np.exp(z) + np.exp(-z) + nu
    return np.exp(z) / total, nu / total, np.exp(-z) / total


def expected_points(b, h, nu, home, away):
    win, draw, loss = odds(b, h, nu, home - away)
    return 3 * win + draw, 3 * loss + draw


def fit_match_model(gaps, home_goals, away_goals):
    gaps, home_goals, away_goals = map(np.asarray, (gaps, home_goals, away_goals))
    outcome = np.sign(home_goals - away_goals)

    def negative_log_likelihood(params):
        b, h, log_nu = params
        win, draw, loss = odds(b, h, math.exp(log_nu), gaps)
        chance = np.where(outcome > 0, win, np.where(outcome < 0, loss, draw))
        return -np.log(chance).sum()

    result = minimize(negative_log_likelihood, [0.05, 0.1, math.log(0.6)], method="BFGS")
    b, h, log_nu = result.x
    return float(b), float(h), float(math.exp(log_nu))


def match_points(home_goals, away_goals):
    if home_goals > away_goals:
        return 3, 0
    if home_goals < away_goals:
        return 0, 3
    return 1, 1


def score(row):
    home, away = row["score"].split("-")
    return int(home), int(away)


def kick_off_rows(matches):
    for row in matches:
        home, away = rating(row["today_home"]), rating(row["today_away"])
        if home is not None and away is not None:
            yield row, home, away


# ------------------------------------------------------------------------------------------------
# The season forecast
# ------------------------------------------------------------------------------------------------


def edition_key(row):
    return (row["seed"], row["scope"], row["comp"], row["edition"])


def model_for(constants, mechanism):
    """The constants a match settled by `mechanism` is expected with: its own set when the fit has
    one (the sets the game ships, maintainer ruling of 7 Dec 2026), else the pooled set."""
    model = constants.get("by_mechanism", {}).get(mechanism, constants)
    return model["b"], model["h"], model["nu"]


def forecast_points(constants, matches, editions):
    """Each club-edition's OVR-only forecast, recomputed from its issue-time Club OVR with the
    constants of how its league's matches were settled."""
    issue_ovr = {}
    for row in editions:
        issue_ovr.setdefault(edition_key(row), {})[row["club"]] = float(row["ovr"])
    points = defaultdict(float)
    for row in matches:
        ratings = issue_ovr.get(edition_key(row))
        if not ratings:
            continue
        stand_in = sum(sorted(ratings.values())) / len(ratings)
        home = ratings.get(row["home"], stand_in)
        away = ratings.get(row["away"], stand_in)
        home_xp, away_xp = expected_points(*model_for(constants, row["mechanism"]), home, away)
        points[edition_key(row) + (row["home"],)] += float(home_xp)
        points[edition_key(row) + (row["away"],)] += float(away_xp)
    return points


def club_seasons(constants, matches, editions):
    """One record per closed, complete club-edition, with its forecast and last season's gap."""
    forecast = forecast_points(constants, matches, editions)
    records = {}
    for row in editions:
        if row["partial"] == "true" or int(row["actual_games"]) == 0:
            continue
        key = edition_key(row) + (row["club"],)
        games = int(row["actual_games"])
        actual = int(row["actual"])
        records[key] = {
            "row": row,
            "games": games,
            "actual": actual,
            "forecast": forecast[key],
            "gap_per_game": (actual - forecast[key]) / games,
        }
    for (seed, scope, comp, edition, club), record in records.items():
        previous = records.get((seed, scope, comp, edition - 1, club))
        record["last_gap"] = previous["gap_per_game"] if previous else None
    return records


def fit_rho(records):
    pairs = [(r["last_gap"], r["gap_per_game"]) for r in records.values() if r["last_gap"] is not None]
    x = np.array([p[0] for p in pairs])
    y = np.array([p[1] for p in pairs])
    return float((x @ y) / (x @ x)), len(pairs)


def fit_sigma(records, rho):
    scaled = []
    for record in records.values():
        carried = rho * (record["last_gap"] or 0.0) * record["games"]
        error = record["actual"] - (record["forecast"] + carried)
        scaled.append(error / math.sqrt(record["games"] / GAMES_REFERENCE))
    return float(np.std(scaled)), len(scaled)


# ------------------------------------------------------------------------------------------------
# Gate G-R
# ------------------------------------------------------------------------------------------------

PREDICTORS = {
    "ovr+residual": ("ovr", "last_gap"),
    "ovr+reputation": ("ovr", "reputation_at_issue"),
}


def gr_tables(records):
    """Seasons 2 to 5, by division: tables of (points per game, predictors), centred per table."""
    tables = defaultdict(list)
    for record in records.values():
        row = record["row"]
        if row["season"] < 2 or row["reputation_at_issue"] == "-":
            continue
        tables[(row["comp"], edition_key(row))].append(
            {
                "ppg": record["actual"] / record["games"],
                "ovr": float(row["ovr"]),
                "last_gap": record["last_gap"] or 0.0,
                "reputation_at_issue": float(row["reputation_at_issue"]),
            }
        )
    by_division = defaultdict(list)
    for (comp, _), table in tables.items():
        if len(table) < 2:
            continue
        means = {name: np.mean([club[name] for club in table]) for name in table[0]}
        by_division[comp].append([{name: club[name] - means[name] for name in club} for club in table])
    return by_division


def design(tables, predictors):
    clubs = [club for table in tables for club in table]
    x = np.array([[club[name] for name in predictors] for club in clubs])
    y = np.array([club["ppg"] for club in clubs])
    return x, y


def gr_coefficients(records):
    out = {}
    for division, tables in gr_tables(records).items():
        out[division] = {}
        for label, predictors in PREDICTORS.items():
            x, y = design(tables, predictors)
            coefficients, *_ = np.linalg.lstsq(x, y, rcond=None)
            out[division][label] = [float(c) for c in coefficients]
    return out


def held_out_r2(tables, predictors, coefficients):
    x, y = design(tables, predictors)
    residual = y - x @ np.array(coefficients)
    return 1 - (residual @ residual) / (y @ y)


# ------------------------------------------------------------------------------------------------
# Commands
# ------------------------------------------------------------------------------------------------


def fit(out_path, paths):
    matches, editions = parse(paths)
    seeds = require_seeds(matches + editions, FIT_SEEDS, "fit")
    rows = list(kick_off_rows(matches))
    goals = [score(row) for row, _, _ in rows]
    b, h, nu = fit_match_model(
        [home - away for _, home, away in rows], [g[0] for g in goals], [g[1] for g in goals]
    )
    print(f"FIT seeds {seeds[0]}-{seeds[-1]} matches {len(rows)}: b {b:.4f} h {h:.4f} nu {nu:.4f}")
    by_part = defaultdict(list)
    for (row, home, away), (hg, ag) in zip(rows, goals):
        by_part[(row["comp"], row["mechanism"])].append((home - away, hg, ag))
    for (comp, mechanism), part in sorted(by_part.items()):
        if len(part) < 500:
            print(f"FIT_PART {comp} {mechanism}: {len(part)} matches, too few to fit alone")
            continue
        pb, ph, pnu = fit_match_model(*zip(*part))
        print(f"FIT_PART {comp} {mechanism}: {len(part)} matches b {pb:.4f} h {ph:.4f} nu {pnu:.4f}")

    by_mechanism = {}
    for mechanism in sorted({row["mechanism"] for row, _, _ in rows}):
        part = [(home - away, hg, ag) for (row, home, away), (hg, ag) in zip(rows, goals) if row["mechanism"] == mechanism]
        mb, mh, mnu = fit_match_model(*zip(*part))
        by_mechanism[mechanism] = {"b": mb, "h": mh, "nu": mnu}
        print(f"FIT_MECHANISM {mechanism}: {len(part)} matches b {mb:.4f} h {mh:.4f} nu {mnu:.4f}")

    constants = {"b": b, "h": h, "nu": nu, "by_mechanism": by_mechanism}
    records = club_seasons(constants, matches, editions)
    rho, pairs = fit_rho(records)
    sigma, seasons = fit_sigma(records, rho)
    print(f"FIT rho {rho:.4f} from {pairs} consecutive club-editions; sigma {sigma:.3f} from {seasons}")
    for comp in sorted({r["row"]["comp"] for r in records.values()}):
        part = {k: r for k, r in records.items() if r["row"]["comp"] == comp}
        part_rho, part_pairs = fit_rho(part)
        part_sigma, _ = fit_sigma(part, rho)
        print(f"FIT_PART {comp}: rho {part_rho:.4f} ({part_pairs} pairs), sigma {part_sigma:.3f}")

    constants.update(rho=rho, sigma=sigma, gr=gr_coefficients(records), fit_seeds=seeds)
    with open(out_path, "w") as handle:
        json.dump(constants, handle, indent=2, sort_keys=True)
    print(f"FIT constants written to {out_path}")


def holdout(constants_path, paths):
    with open(constants_path) as handle:
        constants = json.load(handle)
    matches, editions = parse(paths)
    seeds = require_seeds(matches + editions, HOLDOUT_SEEDS, "holdout")
    records = club_seasons(constants, matches, editions)

    passed = True
    divisions = gr_tables(records)
    if not divisions:
        print("G-R: no club-season of seasons 2 to 5 to check, FAIL")
        passed = False
    for division, tables in sorted(divisions.items()):
        coefficients = constants["gr"].get(division)
        if coefficients is None:
            print(f"G-R {division}: no fitted coefficients, FAIL")
            passed = False
            continue
        residual = held_out_r2(tables, PREDICTORS["ovr+residual"], coefficients["ovr+residual"])
        reputation = held_out_r2(tables, PREDICTORS["ovr+reputation"], coefficients["ovr+reputation"])
        ok = residual >= reputation - GR_TOLERANCE
        passed &= ok
        clubs = sum(len(table) for table in tables)
        print(
            f"G-R {division}: {clubs} club-seasons, OVR+residual {residual:.3f} vs "
            f"OVR+reputation {reputation:.3f}: {'PASS' if ok else 'FAIL'}"
        )
    print(f"G-R seeds {seeds[0]}-{seeds[-1]}: {'PASS' if passed else 'FAIL'}")

    issue_ovr = {}
    for row in editions:
        issue_ovr.setdefault(edition_key(row), {})[row["club"]] = float(row["ovr"])
    gaps = defaultdict(lambda: defaultdict(list))
    for row, home, away in kick_off_rows(matches):
        hg, ag = score(row)
        home_points, away_points = match_points(hg, ag)
        inputs = {"kick-off": (home, away)}
        ratings = issue_ovr.get(edition_key(row))
        if ratings and row["home"] in ratings and row["away"] in ratings:
            inputs["issue"] = (ratings[row["home"]], ratings[row["away"]])
        for name, (home_ovr, away_ovr) in inputs.items():
            model = model_for(constants, row["mechanism"])
            home_xp, away_xp = expected_points(*model, home_ovr, away_ovr)
            part = gaps[(row["comp"], row["mechanism"])][name]
            part.append(home_points - home_xp)
            part.append(away_points - away_xp)
    match_ok = bool(gaps)
    if not gaps:
        print("MATCH: no league match with both kick-off ratings to check, FAIL")
    for (comp, mechanism), by_input in sorted(gaps.items()):
        for name, values in sorted(by_input.items()):
            mean = float(np.mean(values))
            ok = abs(mean) <= MATCH_TOLERANCE
            match_ok &= ok
            print(
                f"MATCH {comp} {mechanism} {name}: {len(values) // 2} matches, mean points - xP "
                f"{mean:+.4f}: {'PASS' if ok else 'FAIL'}"
            )
    print(f"MATCH seeds {seeds[0]}-{seeds[-1]}: {'PASS' if match_ok else 'FAIL'}")

    pooled = {"engine": constants, "scoreline": constants}
    pooled_ok = calibration_by_gap("pooled", pooled, matches)
    if pooled_ok:
        print("DECISION pooled: every gap band within +-0.05")
        return passed and match_ok
    split_ok = calibration_by_gap("by-mechanism", constants["by_mechanism"], matches)
    print(
        "DECISION "
        + ("by-mechanism: the pooled set misses a gap band, the per-mechanism sets do not" if split_ok
           else "NEITHER: both sets miss a gap band; back to the maintainer")
    )
    return passed and match_ok and split_ok


GAP_BANDS = [(-math.inf, -4.0), (-4.0, -1.5), (-1.5, 1.5), (1.5, 4.0), (4.0, math.inf)]


def calibration_by_gap(label, sets, matches):
    """Mean (points - xP) of each side, by the side's kick-off gap to its opponent."""
    bands = defaultdict(list)
    for row, home, away in kick_off_rows(matches):
        model = sets[row["mechanism"]]
        hg, ag = score(row)
        home_points, away_points = match_points(hg, ag)
        home_xp, away_xp = expected_points(model["b"], model["h"], model["nu"], home, away)
        for gap, gain in ((home - away, home_points - home_xp), (away - home, away_points - away_xp)):
            band = next(i for i, (low, high) in enumerate(GAP_BANDS) if low <= gap < high)
            bands[(row["comp"], row["mechanism"], band)].append(gain)
    ok = bool(bands)
    if not bands:
        print(f"BAND {label}: no league match with both kick-off ratings to check, FAIL")
    for (comp, mechanism, band), values in sorted(bands.items()):
        mean = float(np.mean(values))
        band_ok = abs(mean) <= MATCH_TOLERANCE
        ok &= band_ok
        low, high = GAP_BANDS[band]
        print(
            f"BAND {label} {comp} {mechanism} gap [{low:+.1f}, {high:+.1f}): {len(values)} sides, "
            f"mean points - xP {mean:+.4f}: {'PASS' if band_ok else 'FAIL'}"
        )
    print(f"BAND {label}: {'PASS' if ok else 'FAIL'}")
    return ok


def scopes(paths):
    matches, _ = parse(paths)
    require_seeds(matches, range(1, 41), "scopes", complete=False)
    mechanisms = defaultdict(set)
    switches = defaultdict(list)
    for row in sorted(matches, key=lambda row: row["date"]):
        for club in (row["home"], row["away"]):
            key = edition_key(row) + (club,)
            mechanisms[key].add(row["mechanism"])
            history = switches[key]
            if not history or history[-1] != row["mechanism"]:
                history.append(row["mechanism"])
    counts = defaultdict(lambda: defaultdict(int))
    for key, seen in mechanisms.items():
        (_, scope, comp, _, _) = key
        kind = "mixed" if len(seen) > 1 else next(iter(seen))
        counts[(scope, comp)][kind] += 1
        if len(seen) > 1:
            counts[(scope, comp)]["switches"] += len(switches[key]) - 1
    for (scope, comp), kinds in sorted(counts.items()):
        total = sum(value for name, value in kinds.items() if name != "switches")
        shares = ", ".join(
            f"{name} {kinds[name]} ({kinds[name] / total:.1%})" for name in ("engine", "scoreline", "mixed")
        )
        print(f"SCOPES {scope} {comp}: {total} club-editions: {shares}; mechanism switches {kinds['switches']}")


def refused(call):
    try:
        call()
    except SystemExit:
        return True
    return False


def selftest():
    rng = np.random.default_rng(7)
    b, h, nu = 0.07, 0.12, 0.6
    gaps = rng.normal(0, 4, 40000)
    win, draw, _ = odds(b, h, nu, gaps)
    u = rng.random(len(gaps))
    home_goals = np.where(u < win, 1, np.where(u < win + draw, 0, 0))
    away_goals = np.where(u < win, 0, np.where(u < win + draw, 0, 1))
    fb, fh, fnu = fit_match_model(gaps, home_goals, away_goals)
    print(f"SELFTEST match model: b {fb:.4f} (0.07) h {fh:.4f} (0.12) nu {fnu:.4f} (0.6)")
    assert abs(fb - b) < 0.005 and abs(fh - h) < 0.03 and abs(fnu - nu) < 0.04

    records = {}
    for club in range(4000):
        last = rng.normal(0, 0.3)
        records[club] = {"last_gap": last, "gap_per_game": 0.45 * last + rng.normal(0, 0.2)}
    rho, _ = fit_rho(records)
    print(f"SELFTEST rho: {rho:.4f} (0.45)")
    assert abs(rho - 0.45) < 0.03

    assert not calibration_by_gap("empty", {}, []), "no rows must not pass a calibration"
    print("SELFTEST empty input fails the calibration")

    missing_seed = [{"seed": seed} for seed in FIT_SEEDS if seed != 32]
    assert refused(lambda: require_seeds(missing_seed, FIT_SEEDS, "fit")), "a missing seed must be refused"
    print("SELFTEST a missing seed is refused")

    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as log:
        log.write("BOARD_FIT seed 27: RUN FAILED: the world did not build\n")
    try:
        assert refused(lambda: parse([log.name])), "a log with a failed seed must be refused"
    finally:
        os.unlink(log.name)
    print("SELFTEST a log with a failed seed is refused")
    print("SELFTEST PASS")


if __name__ == "__main__":
    command, *arguments = sys.argv[1:] or ["selftest"]
    if command == "selftest":
        selftest()
    elif command == "fit":
        fit(arguments[0], arguments[1:])
    elif command == "holdout":
        # Every gate must pass, the calibration through one of the two sets, or the command fails.
        sys.exit(0 if holdout(arguments[0], arguments[1:]) else 1)
    elif command == "scopes":
        scopes(arguments)
    else:
        sys.exit(__doc__)
