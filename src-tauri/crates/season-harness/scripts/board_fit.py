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

      Pooled or per-settlement: the per-mechanism constants (engine, and scoreline for dormant
      matches) are the sets the game ships, so they are the ones that gate — every band of every
      division and mechanism within +-0.05. The pooled constants are a diagnostic only, printed
      alongside: their pass never stands in for a shipped set that misses a band. Only a
      constants file with no per-mechanism sets gates on the pooled ones. The command exits 1
      unless G-R, the match model and the gating calibration set pass, and a gate with no rows
      to check fails.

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
from contextlib import redirect_stdout
from io import StringIO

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
    # No consecutive club-editions (one season per run), or none with a gap: rho cannot be
    # estimated, and a NaN must never reach the constants file.
    if not pairs or x @ x == 0:
        sys.exit(f"rho cannot be fitted: {len(pairs)} consecutive club-editions with a usable gap")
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
        if not 2 <= row["season"] <= 5 or row["reputation_at_issue"] == "-":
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
        if not any(r["last_gap"] for r in part.values()):
            print(f"FIT_PART {comp}: no consecutive club-editions with a gap, rho not fitted")
            continue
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
    for division in unchecked_divisions(constants, divisions):
        print(f"G-R {division}: fitted, but no held-out club-season to check it on, FAIL")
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
    # A fitted division with no rated held-out match is in no MATCH group: fail it here, as G-R
    # and BAND do, or it drops out of the match check unseen.
    for division in unchecked_divisions(constants, {comp for comp, _mechanism in gaps}):
        print(
            f"MATCH {division}: fitted, but no held-out league match with both kick-off "
            "ratings, FAIL"
        )
        match_ok = False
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

    return passed and match_ok and calibration_gate(constants, matches)


def unchecked_divisions(constants, divisions):
    """The divisions the fit has G-R coefficients for and the held-out rows have no table of: each
    fails the gate, or a division missing from the log would drop out of it unseen."""
    return sorted(set(constants["gr"]) - set(divisions))


def calibration_gate(constants, matches):
    """The gap-band calibration of the sets the game selects (`model_for`): the per-settlement
    sets when the fit has them, which the game ships (maintainer ruling of 7 Dec 2026). The pooled
    set is a diagnostic only: its pass must not stand in for a shipped set that misses a band."""
    pooled = {"engine": constants, "scoreline": constants}
    pooled_ok = calibration_by_gap("pooled", pooled, matches)
    # A fitted division with no rated held-out match is in no band: fail it here, as G-R does,
    # or it drops out of the calibration unseen.
    rated = {row["comp"] for row, _, _ in kick_off_rows(matches)}
    missing = sorted(set(constants.get("gr", {})) - rated)
    for division in missing:
        print(f"BAND {division}: fitted, but no held-out rated match to check it on, FAIL")
    if "by_mechanism" not in constants:
        gated = pooled_ok and not missing
        print(f"DECISION pooled (no per-settlement sets): {'PASS' if gated else 'FAIL'}")
        return gated
    split_ok = calibration_by_gap("by-mechanism", constants["by_mechanism"], matches)
    gated = split_ok and not missing
    print(
        f"DECISION by-mechanism, the sets the game ships: {'PASS' if gated else 'FAIL'} "
        f"(pooled, diagnostic: {'PASS' if pooled_ok else 'FAIL'})"
    )
    return gated


GAP_BANDS = [(-math.inf, -4.0), (-4.0, -1.5), (-1.5, 1.5), (1.5, 4.0), (4.0, math.inf)]


def calibration_by_gap(label, sets, matches):
    """Mean (points - xP) of each side, by the side's kick-off gap to its opponent."""
    bands = defaultdict(list)
    missing_models = {
        (row["comp"], row["mechanism"])
        for row in matches
        if sets.get(row["mechanism"]) is None
    }
    for row, home, away in kick_off_rows(matches):
        comp, mechanism = row["comp"], row["mechanism"]
        model = sets.get(mechanism)
        if model is None:
            continue
        hg, ag = score(row)
        home_points, away_points = match_points(hg, ag)
        home_xp, away_xp = expected_points(model["b"], model["h"], model["nu"], home, away)
        for gap, gain in ((home - away, home_points - home_xp), (away - home, away_points - away_xp)):
            band = next(i for i, (low, high) in enumerate(GAP_BANDS) if low <= gap < high)
            bands[(comp, mechanism, band)].append(gain)
    ok = bool(bands) and not missing_models
    if not bands and not missing_models:
        print(f"BAND {label}: no league match with both kick-off ratings to check, FAIL")
    for comp, mechanism in sorted(missing_models):
        print(f"BAND {label} {comp} {mechanism}: no fitted settlement model, FAIL")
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


def scenario(name, run, failures):
    """One independently reported selftest case: a failure is recorded and reported, and the
    remaining cases still run, instead of the first assertion stopping the whole selftest."""
    try:
        run()
    except AssertionError as exc:
        failures.append(name)
        print(f"SELFTEST {name}: FAIL ({exc})")
    else:
        print(f"SELFTEST {name}: PASS")


def test_missing_settlement_fails_but_checks_fitted_bands(scoreline_home_rating):
    """Given held-out rows for both mechanisms and only an engine model,
    when the calibration gate runs,
    then it reports the missing scoreline model, checks the engine band and fails.
    """
    engine_rows = [
        {"mechanism": "engine", "comp": "eng1", "today_home": "60", "today_away": "60",
         "score": result}
        for result in ("1-0", "1-1", "0-1")
    ]
    scoreline_row = dict(engine_rows[0], mechanism="scoreline", today_home=scoreline_home_rating)
    model = {"b": 0.07, "h": 0.0, "nu": 1.0}
    constants = dict(model, by_mechanism={"engine": model})

    output = StringIO()
    with redirect_stdout(output):
        passed = calibration_gate(constants, [*engine_rows, scoreline_row])

    lines = output.getvalue().splitlines()
    assert not passed
    assert "BAND by-mechanism eng1 scoreline: no fitted settlement model, FAIL" in lines
    assert any(
        line.startswith("BAND by-mechanism eng1 engine gap ") and line.endswith(": PASS")
        for line in lines
    )
    print(
        f"SELFTEST missing settlement fails while fitted engine bands are checked "
        f"(scoreline home rating {scoreline_home_rating})"
    )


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

    unpaired = {club: {"last_gap": None, "gap_per_game": 0.1} for club in range(10)}
    assert refused(lambda: fit_rho(unpaired)), "a fit with no consecutive club-editions must be refused"
    print("SELFTEST rho with no consecutive club-editions is refused")

    def edition_record(season, comp="eng1", club="a", ovr="60"):
        row = {"seed": 21, "scope": "s", "comp": comp, "edition": 2025 + season, "season": season,
               "ovr": ovr, "reputation_at_issue": "50", "club": club}
        return {"row": row, "actual": 30, "games": 20, "last_gap": 0.1}
    late = {i: edition_record(6, club=c, ovr=o) for i, (c, o) in enumerate([("a", "60"), ("b", "70")])}
    assert not gr_tables(late), "G-R reads seasons 2 to 5 only, never season 6"
    print("SELFTEST G-R leaves out season 6")

    fitted = {"gr": {"eng1": {}, "por1": {}}}
    assert unchecked_divisions(fitted, {"eng1": []}) == ["por1"], "a fitted division with no rows must fail"
    print("SELFTEST a fitted division missing from the held-out rows fails G-R")

    # A 5-point favourite at home, so favourite and underdog fall in different gap bands and their
    # errors cannot cancel. The results are the pooled set's own odds at that gap (b 0.07, h 0,
    # nu 1: 45.4% home wins, 32.0% draws, 22.6% away wins), so the pooled set passes every band.
    # The shipped set's slope of 0.5 expects 2.8 points of the favourite, so the gate must fail.
    gapped = [{"mechanism": "engine", "comp": "eng1", "today_home": "65", "today_away": "60",
               "score": score_text}
              for score_text, count in (("1-0", 454), ("1-1", 320), ("0-1", 226))
              for _ in range(count)]
    pooled_fit = {"b": 0.07, "h": 0.0, "nu": 1.0}
    assert calibration_by_gap("pooled", {"engine": pooled_fit}, gapped), "the pooled set fits these"
    shipped_off = dict(pooled_fit, by_mechanism={"engine": {"b": 0.5, "h": 0.0, "nu": 1.0}})
    assert not calibration_gate(shipped_off, gapped), "a pooled pass must not stand in for the shipped set"
    print("SELFTEST the calibration gate reads the shipped sets")

    # A fitted division with no held-out rated matches must fail MATCH and BAND, as it does G-R:
    # checked at the gate and through a real holdout, whose MATCH line is the assertion (the
    # Boolean alone could be carried by BAND failing first). The same fixture without the
    # unrated division is the passing control, reported as its own scenario.
    model = {"b": 0.07, "h": 0.0, "nu": 1.0}
    table_coefficients = {"ovr+residual": [0.0, 0.0], "ovr+reputation": [0.0, 0.0]}
    rows = []
    for seed in HOLDOUT_SEEDS:
        for club, actual in (("a", 40), ("b", 20)):
            rows.append(
                f"BOARD_FIT_EDITION seed={seed} season=2 edition=2027 scope=test "
                f"comp=eng1 club={club} ovr=60 reputation_at_issue=50 actual={actual} "
                "actual_games=20 partial=false"
            )
        # Equal-rated sides with an even split of wins and draws: both ratings inputs (60/60)
        # and every band see the model's own expected points, so MATCH passes on its own.
        for score_text in ("1-0", "1-1", "0-1"):
            rows.append(
                f"BOARD_FIT_MATCH seed={seed} season=2 edition=2027 scope=test comp=eng1 "
                f"mechanism=engine home=a away=b today_home=60 today_away=60 "
                f"score={score_text} date=2026-09-01"
            )

    def run_rated_holdout(constants):
        with tempfile.TemporaryDirectory() as tmp:
            constants_path = os.path.join(tmp, "constants.json")
            rows_path = os.path.join(tmp, "rows.txt")
            with open(constants_path, "w") as handle:
                json.dump(constants, handle)
            with open(rows_path, "w") as handle:
                handle.write("\n".join(rows))
            output = StringIO()
            with redirect_stdout(output):
                passed = holdout(constants_path, [rows_path])
        return passed, output.getvalue()

    def fitted_division_without_rated_matches_fails():
        """Given a fitted division `por1` with no rated held-out rows beside the fitted `eng1`,
        when the calibration gate and a real holdout run,
        then the BAND gate fails and the MATCH gate names `por1` and fails.
        """
        fitted_extra = dict(
            pooled_fit,
            by_mechanism={"engine": pooled_fit},
            gr={"eng1": {}, "por1": {}},
        )
        assert not calibration_gate(fitted_extra, gapped), (
            "a fitted division with no rated held-out matches must fail the BAND gate"
        )

        constants_with_por1 = dict(
            model,
            by_mechanism={"engine": model},
            gr={"eng1": table_coefficients, "por1": table_coefficients},
        )
        passed_with_por1, output_with_por1 = run_rated_holdout(constants_with_por1)
        assert not passed_with_por1
        assert (
            "MATCH por1: fitted, but no held-out league match with both kick-off ratings, FAIL"
            in output_with_por1
        ), "MATCH must name the fitted division it has no rated matches for"
        assert "MATCH seeds 33-40: FAIL" in output_with_por1, (
            "the missing division must fail the MATCH gate itself"
        )

    def a_control_without_the_unrated_division_passes():
        """Given the same fixture with only the fitted division `eng1` in the constants,
        when a real holdout runs,
        then MATCH passes.
        """
        constants_control = dict(
            model,
            by_mechanism={"engine": model},
            gr={"eng1": table_coefficients},
        )
        passed_control, output_control = run_rated_holdout(constants_control)
        assert passed_control, output_control
        assert "MATCH seeds 33-40: PASS" in output_control

    failures = []
    scenario(
        "a fitted division missing from the rated rows fails MATCH and BAND",
        fitted_division_without_rated_matches_fails,
        failures,
    )
    scenario(
        "a control without the unrated division passes MATCH",
        a_control_without_the_unrated_division_passes,
        failures,
    )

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
    test_missing_settlement_fails_but_checks_fitted_bands("60")
    test_missing_settlement_fails_but_checks_fitted_bands("-")
    assert not failures, f"selftest scenarios failed: {failures}"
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
