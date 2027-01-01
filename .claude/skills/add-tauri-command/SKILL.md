---
name: add-tauri-command
description: Expose new backend behaviour to the frontend over Tauri IPC. Covers the _internal function split so MCP tools can share the logic, atomic mutation via mutate_active_game_for, translation-key errors, registration in the invoke handler, the typed service wrapper, store update, tests on both sides, and the docs/ARCHITECTURE.md command table.
when_to_use: Adding a new Tauri command, changing an existing command's signature, or wiring a new backend action into the UI.
argument-hint: "[command name and what it does]"
allowed-tools: Read, Edit, Write, Grep, Glob, Bash(cargo test*), Bash(cargo clippy*), Bash(npm exec --no -- vitest run src/services), Bash(npm exec --no -- tsc --noEmit)
---

# Adding a Tauri command

Every frontend↔backend interaction goes through `invoke()`. The layering is strict, and the
`_internal` split is what keeps the MCP server from becoming a second copy of the game.

---

## 1. Write the command in `src-tauri/src/commands/`

One module per area — `squad.rs`, `transfers.rs`, `contracts.rs`, `club.rs`, `time.rs`, … Put it
where its siblings live rather than starting a new module.

**Split it in two.** The `#[tauri::command]` wrapper does IPC plumbing only; the real work lives
in a plain `*_internal` function that takes `&StateManager`. The wrapper is <= 50 lines including
its signature; the root Code quality section defines the other layer and size limits. Commands and MCP
adapt the same seam; application code never imports either adapter. For example:

```rust
pub fn set_play_style_internal(
    state: &StateManager,
    career: Career,
    play_style: &str,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        // validate first — see below
        // then mutate
        Ok(())
    })
}

#[tauri::command]
pub fn set_play_style(
    state: State<'_, Arc<StateManager>>,
    play_style: String,
    career_token: u64,
) -> Result<Game, String> {
    set_play_style_internal(&state, Career::Token(career_token), &play_style)
}
```

This is not ceremony. The MCP server (`src-tauri/src/mcp_server/tools_impl/`) calls the same
`_internal` function, so an agent playing the game and a human clicking a button run identical
logic. A command whose body lives inside the `#[tauri::command]` fn cannot be reached from MCP
without duplicating it.

### Mutate atomically

Use `mutate_active_game_for` from `src-tauri/src/commands/util.rs`. A screen passes the
`career_token` of the career it shows, so that a late request can't change another career; an MCP
tool passes `Career::Active`. It borrows the game under the lock, mutates in place, and clones
**once** for the response — the old `get_game(clone)` → mutate → `set_game` pattern deep-cloned the
whole world twice per command and lost updates when the GUI and an MCP agent acted concurrently.

**Validate before you mutate.** The closure operates on the live game, so anything changed before
an early `Err` return persists. Check preconditions up front, then mutate.

### Errors are translation keys

Return `"be.error.noTeamAssigned"`, not `"No team assigned"`. The frontend resolves these through
`src/utils/backendI18n.ts`. A new error key must be added to every locale file — use
`/add-ui-string`.

## 2. Register it

Add the command to the `tauri::generate_handler![…]` list in `src-tauri/src/lib.rs`. If you
created a new module, add `pub mod` and the `pub use` re-export in `src-tauri/src/commands/mod.rs`.

Forgetting registration compiles fine and fails at runtime with an unhelpful IPC error.

## 3. Wrap it in a service

Components never call `invoke()`. Add a typed wrapper to the matching
`src/services/<area>Service.ts`:

```ts
export async function setPlayStyle(playStyle: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_play_style", { playStyle });
}
```

`invokeForCareer` (`src/services/careerInvoke.ts`) sends the token of the career on screen as
`careerToken`. Add the command's name to the list there. A command without a `career_token` uses
`invoke`. A write that waits its turn takes the token when it is asked for and passes it as the third
argument, as `src/components/match/matchCommands.ts` does.

**Argument names are camelCase on the TypeScript side** and snake_case in Rust — Tauri converts
between them. Getting this wrong produces a runtime "missing required key" error, not a compile
error, so mirror an existing wrapper exactly.

Types come from `src/store/types.ts` or `src/store/gameStore.ts`. No `any`.

If the command returns a type the screens receive that `Game` or `SquadPlayer` already reach, its
TypeScript is generated: derive `TS` on any new Rust type, regenerate with
`OFM_UPDATE_TS_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml --test wire_types`, and
commit `src/store/generated/`. Never edit those files by hand (`src-tauri/CLAUDE.md`, "Wire types
are generated"). A response type outside those roots generates nothing until it is added to
`visit_wire_roots` in `src-tauri/tests/wire_types.rs`: regenerating alone writes no file for it.

## 4. Update the store

Commands that return game state feed `gameStore`. Follow the existing call sites: call the
service, then set store state. Never mutate store state in place.

## 5. Test both sides

Backend, in a `#[cfg(test)]` module in the same file — test the `_internal` function, which needs
no Tauri runtime:

```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib      # command tests live in the lib target
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

`cargo test --bin` matches **zero** tests and exits 0. It is not a check.

Frontend: `src/services/<area>Service.test.ts`, mocking `@tauri-apps/api/core`. Existing service
tests show the shape. Cover the failure path — a command that returns `Err` must surface a usable
message.

Use `/write-tests` before implementation. Test wrapper equivalence at the
public adapter seam: Tauri/service arguments, errors and returned state match the shared function;
where an MCP counterpart exists, verify it delegates to that seam too. Do not stop at helper-only
tests. Test failure atomicity and read persisted changes through a fresh reader. For an existing
MCP counterpart, run `--lib --features mcp`; UI-only commands need no invented MCP route.
Use `ofm-test-reviewer` for observed fix-removal evidence.

## 6. Update the docs

`docs/ARCHITECTURE.md` has command tables (Game Lifecycle, Match, Team Management, Settings). Add
your row. An out-of-date table is worse than none.

If the command should also be available to AI agents, continue with `/add-mcp-tool`.

---

## Checklist

- [ ] Logic in a `*_internal(&StateManager, …)` function; `#[tauri::command]` is a thin wrapper
- [ ] Mutations go through `mutate_active_game_for`, with validation before mutation
- [ ] Errors are translation keys, added to every locale
- [ ] Registered in `generate_handler![…]` in `src-tauri/src/lib.rs`
- [ ] New modules re-exported from `commands/mod.rs`
- [ ] Typed wrapper in `src/services/`, camelCase args, no `any`
- [ ] A changed or new wire type reached from `Game` or `SquadPlayer`: `TS` derived, `src/store/generated/` regenerated and committed. A response type outside those roots is added to `visit_wire_roots` in `src-tauri/tests/wire_types.rs`.
- [ ] Store updated without in-place mutation
- [ ] Backend test on the `_internal` fn (`cargo test --lib`), written first
- [ ] Frontend service test including the error path
- [ ] `docs/ARCHITECTURE.md` command table updated
- [ ] `cargo clippy --workspace --all-targets` and `npm exec --no -- tsc --noEmit` green
