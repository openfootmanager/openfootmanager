---
name: add-domain-field
description: Add a field to a domain type so it survives save/load. Covers serde defaults, repository mappings, schema migrations, round-trip tests and the frontend type and translated label.
when_to_use: Adding a field to Team, Player, Staff, Manager, League, or any other type in the domain crate; or when a new field works in memory but is empty after saving and reloading.
argument-hint: "[type and field, e.g. Team.youth_budget]"
allowed-tools: Read, Edit, Write, Grep, Glob, Bash(cargo test*), Bash(cargo clippy*), Bash(cargo fmt*)
---

# Adding a domain field

A default lets older serialized data load, including JSON stored in SQLite.
It cannot create a column. If a field needs its own column, update the schema
and the repository together or the field can disappear on reload.

Start with `/write-tests`: name the GWT scenarios and write the test cases first.
Include a non-default SQL round-trip via a fresh reader and an old-save fixture with the new
serialized field absent.
Typed-field tests may need the field declaration and minimal constructor/struct-literal updates to
compile; add only that scaffolding before observing RED. A compile error is not behavioural evidence.
Observe the old-save incompatibility before adding its serde default, and the SQL round-trip failure
before persistence and migration support. If existing serde behaviour already supplies the intended
default, label that passing test characterization; do not invent a failure. Then complete all six
steps below, including the required serde default before committing.

---

## 1. The domain type

`src-tauri/crates/domain/src/` — `team.rs`, `player.rs`, `staff.rs`, `manager.rs`, `league.rs`, …

```rust
pub struct Team {
    // …
    #[serde(default)]
    pub youth_budget: i64,
}
```

Use `#[serde(default = "default_youth_budget")]` with a function when zero, empty, or `None` is
the wrong value for an old save. Think about what a save written *before* this feature existed
should look like once loaded — that is what the default has to produce.

Domain types may hold data, constructors, `Default` and pure value semantics. Outcome-deciding
game rules and I/O belong in `ofm_core`; follow the root Code quality layering rules.

## 2. The repository

Check how the repository stores the field. For a new column on `Team`, update
[team_repo.rs](../../../src-tauri/crates/db/src/repositories/team_repo.rs) in these places.

1. Add the column to the `INSERT OR REPLACE INTO teams (…)` list in `upsert_team`.
2. **Its `VALUES (?1, ?2, …, ?N)` run** — add one more placeholder. The count must match the
   column list exactly or the insert fails at runtime.
3. **The `params![…]` list** — add the value, in the same position as the column.
4. **`row_to_team`'s positional mapping** — `row.get(N)?`. Appending at the end is safest;
   inserting in the middle shifts every index after it, and nothing will tell you if you miss one.
5. Update both `SELECT` lists in `load_all_teams` and `load_team`. If old rows can
   contain NULL and the reader expects a value, use `COALESCE(youth_budget, <default>)`.

   **`<default>` must be the same value your serde default produces.** These are two independent
   fallbacks for the same field: serde covers a save loaded from JSON, `COALESCE` covers a row
   written before the migration. If step 1 used `#[serde(default = "default_youth_budget")]`
   returning `500_000`, then `COALESCE(youth_budget, 0)` makes the same save load differently
   depending on which path it came through. Either match the two, or give the column a non-null
   SQL `DEFAULT` in the migration and drop the `COALESCE`.

Other repositories can have different numbers of readers and writers. Check each one.

## 3. The migration

For a schema change, follow [Adding a migration](../../../docs/SAVE_SYSTEM_DESIGN.md#adding-a-migration).
Register the SQL file in `MIGRATIONS`, raise `EXPECTED_MIGRATION_COUNT` and append
its fingerprint to `SHIPPED`.
The runner skips scripts already applied to a save.

## 4. Prove it round-trips

This is the step that catches the dropped-column bug, so write it before the repository edits.

In `src-tauri/crates/db/`, extend the nearest existing round-trip test: build a value with the new
field set to something **non-default**, save it, load it through a fresh reader, assert the field
survived. Separately deserialize an old-save fixture without the field and assert its intended default.
Run the named regression with only the fix removed in a disposable copy. A test
that uses the default value passes even when the column is missing entirely.

```bash
cargo test --manifest-path src-tauri/Cargo.toml -p db
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

## 5. The rest of the backend

- Game logic for the field goes in `ofm_core`, not `domain`.
- If the field should reach the match engine, **do not** import `domain` into `engine`. Add the
  field to the engine's own mirror type and extend the conversion in `ofm_core/turn/`.
- If an AI agent should be able to read or set it, see `/add-mcp-tool`.

## 6. The frontend

- If the type reaches the screens, regenerate its TypeScript and commit `src/store/generated/`:
  `OFM_UPDATE_TS_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml --test wire_types`. A
  new type on the field needs `#[derive(TS)]`. Never edit the generated files by hand (see
  `src-tauri/CLAUDE.md`, "Wire types are generated").
- Until the screens read the generated types (#589), also add the field to the matching
  hand-written TypeScript type (`src/store/types.ts` or the relevant service types).
- Any label, unit, or tooltip for it is a user-facing string → `/add-ui-string`, every locale.

---

## Checklist

- [ ] Field added to the `domain` type with `#[serde(default)]` or an explicit default fn
- [ ] Default value is correct for a save written before the field existed
- [ ] For a new column, checked every [repository mapping](#2-the-repository) and old row default
- [ ] For a schema change, migration registered and upgrade from the previous schema tested
- [ ] Non-default SQL round-trip and absent-field old-save default test, written first and seen failing
- [ ] `cargo test --workspace` and `cargo clippy --workspace --all-targets` green
- [ ] `src/store/generated/` regenerated (`OFM_UPDATE_TS_TYPES=1 … --test wire_types`) and committed
- [ ] Frontend type updated; any new label translated into every locale
