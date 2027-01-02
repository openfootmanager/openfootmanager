# Club seasons (#524)

Run `tests/measure_economy.rs` in the cloud from the repository root. The existing
income summaries and the new `CLUB` lines come from the same `EconomyLog`.

```sh
OFM_MEASURE_WORLD=shipped OFM_MEASURE_SEED=1 OFM_MEASURE_SEASONS=10 cargo test --release --locked --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_economy -- --ignored --nocapture
```

Each `CLUB` line identifies the world, seed, season of the run (from 1) and club.
The manager's rollover closes the reporting period for every club, even across
hemispheres. Split divisions count once. Read the division and completed purchases
before rollover, while the players who will retire still have their ledgers.
Read squad size, weekly wages, available transfer budget and expiries afterwards.

| Field | Meaning |
| --- | --- |
| `squad_size` | Players registered here, including the academy and borrowed players |
| `weekly_wage_bill` | Players and staff, with the game's wage split on loans |
| `transfer_budget` | Available budget including any rollover refill |
| `transfers_in`, `transfers_out` | Purchases and sales since the previous rollover or opening. `ContractSource::Transfer` includes loan purchases and zero-fee deals. Temporary moves, free agents and renewals are separate. |
| `contracts_expiring` | Player contracts in a warning stage today, counted at their owner even during a loan |

All six start unbounded. Read percentiles from the shipped run above, keeping
each seed and world separate. Never average seeds or fit a limit to a fixture.
To replay with measured limits, set `OFM_CLUB_BOUNDS` to a JSON object mapping
each bounded field name to `[minimum, maximum]`, both inclusive. Unlisted
fields still print. The first breach stops the run after that season's rows.

## Market values (#1539)

`tests/measure_market_values.rs` prints, for each season, the clubs' cash, wages
and fees, the players' values and the deals, and where the best players play.

```sh
OFM_MEASURE_WORLD=shipped OFM_MEASURE_SEED=1 OFM_MEASURE_SEASONS=20 cargo test --release --locked --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_market_values -- --ignored --nocapture
```

`OFM_MEASURE_WORLD=authored` puts an author's price, four times what he is worth
on the opening day, on every opening player. Worth is what a player's rating and
age give on the day of the deal. The fees over worth are printed twice: for every
deal, and for the opening players alone. Later in a run most deals can be for
players no author priced, so only the second set tells whether fees follow the
author's prices. Harness runs begin no loans, so the loan options used stay
at 0. Compare builds seed by seed.

## Timing

`TIME` lines are wall milliseconds, separate from replay comparisons. The
economy measurement includes daily invariants, rollover and accounting.
World creation and printing are outside the timer. For the ordinary suite's
profile use the same command with `OFM_MEASURE_WORLD=gate` and omit `--release`.
For the four-club-per-division world, the existing compact replay test times
one season including rollover without the harness observers. It prints the
opening date because that fixture follows the current year.

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml -p ofm_core --test determinism_tests a_new_season_reuses_no_fixture_id_from_the_last -- --exact --nocapture
```

The old flat-league scenario never rolled over (removed in `fe4feea7f`).
Keep the real-calendar gate at two seasons. In the [29 Dec 2026 nightly
log](https://github.com/openfootmanager/openfootmanager/actions/runs/52506504070/job/162441567552),
the ten-season supply test crossed 60 seconds at 11:06:21 UTC and printed
seed 1 at 11:07:34, about 133 seconds under concurrent load. That alone
exceeds the gate file's 120-second budget. The run then failed on youth
intake ([#1694](https://github.com/openfootmanager/openfootmanager/issues/1694)).
The estimate includes setup and predates this measurement.

## The world's year (#1802)

`tests/measure_world_year.rs` plays one career and prints a line per rollover. Its module comment
lists the careers and settings. The career stays in England unless `OFM_MEASURE_RUN` says otherwise.

| Field | Meaning |
| --- | --- |
| `days_since_last` | Days since the rollover before |
| `developed`, `developed_early` | Players the rollover changed, and those it had already changed less than a year before, give or take 30 days. Lower bounds: one who develops without a change is not seen |
| `intakes`, `intakes_early` | The same for clubs that took a new youngster |
| `retired_of` | `age:retired/players of that age before the rollover` |
| `idle` | `country:last match:days` where every league table ended more than 28 days before |
| `held` | `competition:season:played/fixtures` for each competition that has not ended |

After a move the run also fails when the yearly work falls more than 30 days from its anniversary,
or when a country stands idle past the day its next season should open.

A `WORLDCUP` line follows for each World Cup seen so far, with its first and last match.

## Randomness outside the seed

No ambient draw deciding a seeded match, day or rollover was found in the
audited paths. The remaining draws serve these purposes in `ofm_core/src`.

* `transfers/bids.rs` and `transfers/loans.rs` mint offer IDs.
  `messages.rs` mints a completion ID that `transfers/notifications.rs`
  replaces with one referring to the offer. `finances/journal.rs` mints
  unkeyed cash post IDs. The fingerprint normalizes random IDs while keeping
  terms, amounts and references. None of these IDs is a club metric.
* `generator/definitions.rs` and `generator/world_io.rs` assign world metadata
  IDs. `generator/package.rs` uses a random extraction directory name.
* `seed::fresh_seed` starts unseeded generation or imports without a seed
  (`generator/mod.rs`, `generator/world_io.rs`, `world/build.rs`).
  `WorldSpec` supplies the seed and opening year explicitly.

The workspace entropy bans and `src-tauri/tests/seeded_randomness.rs` guard
the common entry points. Passing `SysRng` solely as a value remains a known
gap in the type ban. The seeded replay checks exercise the resulting world.
