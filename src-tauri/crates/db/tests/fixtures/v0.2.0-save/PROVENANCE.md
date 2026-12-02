# The v0.2.0 save fixture

Written by v0.2.0's own code; do not edit by hand. Regenerate with
`scripts/generate-v020-save-fixture.sh 583`.

- Tag: v0.2.0 (c4c99f2c04d224b6dcf758d350c6c93859d0c29e)
- Seed: 583
- Script version: 2
- Toolchain: rustc 1.95.0 (59807616e 2026-04-14)

Reproducible from the seed: every row of the database and every value in `facts.json` come out
the same. What differs between runs is wall-clock time (the save's created and last-played stamps
in `save_index.json` and the database's `game_meta`, and the index checksum over them) and the
order v0.2.0 inserts `player_match_stats` rows in, not the rows. The script sorts v0.2.0's
name-pool keys, which v0.2.0 reads in a per-process random HashMap order.

`saves/` is the saves folder v0.2.0 left: the save database and `save_index.json`. The career
is synthetic: a generated world, a manager called Fixture Manager born 1 Jan 1980, and the club
with the lowest id, played through its first league match. `facts.json` is
what v0.2.0 reported about it when it wrote it. `Cargo.lock` is the dependency resolution
v0.2.0 was built with (the tag has none).
