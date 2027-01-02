---
name: add-mcp-tool
description: Add an MCP tool to OpenFoot Manager. Follow the checklist at tool_catalog() in tools/mod.rs, including registration, help, visibility, documentation and the end-to-end client.
when_to_use: Adding or changing an MCP tool, exposing an existing Tauri command to agents, or when a tool exists but help_find_tool cannot see it.
argument-hint: "[tool name and what it does]"
allowed-tools: Read, Edit, Write, Grep, Glob, Bash(cargo build*), Bash(cargo test*), Bash(cargo clippy*)
---

# Adding an MCP tool

The MCP server (`src-tauri/src/mcp_server/`, behind the `mcp` Cargo feature) lets AI agents play
the game over JSON-RPC. It is used for agent competitions — see `docs/MCP_SERVER.md`.

Follow the checklist at `tool_catalog()` in `src-tauri/src/mcp_server/tools/mod.rs`.
The paths below start in `src-tauri/src/mcp_server/` unless they give a repository path.

`help_find_tool` searches the catalog. A route without an entry can only be called by someone
who already knows its name. The tests in `tools/tests.rs` compare the router with the catalog
in both directions, check duplicate names before insertion and look for missed registrations
in every area. Run them with `--lib --features mcp`.

---

## 1. Implement it in the right `tools_impl/` module

`src-tauri/src/mcp_server/tools_impl/` — `info.rs`, `time.rs`, `squad.rs`, `training.rs`,
`transfers.rs`, `contracts.rs`, `inbox.rs`, `club.rs`, `scouting.rs`, `season.rs`, `game.rs`,
`live_match.rs`, `help.rs`. Shared helpers (`require_game`, `user_team`, …) are in `helpers.rs`.

**Call the same `_internal` function the Tauri command calls.** Never reimplement game logic here.
If the behaviour has no `_internal` split yet, do that first — see `/add-tauri-command`. Check
that the shared function is reachable in default and `mcp` builds; application code never imports
MCP or commands. Apply the root Code quality limits and use `/write-tests` first.

Return text an agent can actually use. Tools return prose or JSON, not opaque ids: an agent
reading `info_standings` should be able to act on it without a second call. Follow the formatting
of the neighbouring tools in the module, and translate error keys through `formatting.rs`.

**Respect competition-mode information limits.** Full detail for the agent's own team; OVR,
position, age, and condition only for other teams unless the player has been scouted. A new
`info_*` tool that leaks opponent attributes silently breaks competition fairness.

## 2. Register the route

Use the matching area file under `tools/`. For example, a tool implemented in
`tools_impl/squad.rs` belongs in `tools/squad.rs`. Add a call in the relevant registration
function. Give the tool name as a string literal.

- Use `routes.simple` for a tool with no parameters.
- Use `routes.id` for one required string. Pass the same key the schema requires.
- Use `routes.custom` for other inputs. Keep tool-specific schemas in the area file.
  Use `tools/schema.rs` for shared builders and `tools/params.rs` for parameter readers.
  Return a reader's refusal unchanged. Send backend errors through `err_result`.

`tools/registrar.rs` finishes each call through `complete`. The router checks the registered
name against the disabled list once for all three forms. If you add a registration function,
call it from `registrations()` in `tools/mod.rs` without moving existing calls.

## 3. Add the catalog entry

Add `(name, description, category)` to the same area's `CATALOG` or its matching category
slice. Spell the category exactly as it appears in help. Describe what the tool does and
when to use it. For a new area, declare its module and include its slice in `tool_catalog()`.
Keep the order of existing slices because it sets the order in `help_list_categories`.

## 4. Emit `game-state-changed` if it mutates

Any state-mutating tool must emit `app.emit("game-state-changed", ())` via `ctx.app_handle`, so a
GUI watching the agent play refreshes. Read-only tools must not.

## 5. Decide competition-mode visibility

If agents must not have this tool in a competition, add its name to the `Competition` arm of
`disabled_tools()` in `src-tauri/src/mcp_server/config.rs`. It lists the
tools that would let an agent change its own starting conditions or the player's other careers, and
the ones that show more than a player may know.

## 6. Update `docs/MCP_SERVER.md`

Add the row to the right category table **and** update the two counts in the header line
("N tools are available across M categories") and the per-category heading ("### Squad (7 tools)").
Stale counts are how this document rots.

## 7. Add it to the end-to-end client

Add its `CATALOG` entry and its typed method in `src-tauri/crates/mcp-e2e/src/tools.rs`. A test in
`tools/tests.rs` compares that list with the server's tools.

---

## Verify

Finish with `/preflight` for the full default and MCP gate set. These scoped commands use the
same lockfile and warning policy; they do not replace the full preflight.

```bash
cargo build --locked --manifest-path src-tauri/Cargo.toml --features mcp
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --workspace --all-targets --features mcp -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml --workspace
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib --features mcp
```

The `mcp` feature is not compiled by default, so a normal `cargo check` will **not** catch a
mistake in this code. Build **and test** with `--features mcp`. Add one test per GWT scenario
through the shared seam and adapter: wrapper equivalence, errors, competition gating and event
emission. For persistence claims, read the saved database through a fresh reader; a returned
clone does not prove a write. Use `ofm-test-reviewer` for regression effectiveness evidence.

End-to-end, against a running instance:

```bash
# tools/list — confirm the tool appears (and does NOT in competition mode if gated)
curl -X POST http://localhost:3001/mcp -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'

# call it
curl -X POST http://localhost:3001/mcp -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"your_tool","arguments":{}}}'
```

`docs/MCP_SERVER.md` §"Quick Start" has the full launch command.

---

## Checklist

- [ ] Implementation in the right `tools_impl/` module, calling the shared `_internal` function
- [ ] Route registered in the matching `tools/` area
- [ ] Help entry added in that same file with the correct category
- [ ] `game-state-changed` emitted if and only if the tool mutates state
- [ ] Competition-mode gating decided; `config.rs` `disabled_tools()` updated if needed
- [ ] Information-visibility limits respected for other teams' players
- [ ] `docs/MCP_SERVER.md` table row added **and** both tool counts updated
- [ ] `CATALOG` entry and typed method added in `crates/mcp-e2e/src/tools.rs`
- [ ] Builds and lints clean with `--features mcp`
- [ ] Verified via `tools/list` and `tools/call` against a running instance
