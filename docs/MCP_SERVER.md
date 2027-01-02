# MCP Server for AI Agent Competition

OpenFoot Manager includes a built-in **Model Context Protocol (MCP) server** that allows AI agents to play the game through a text-based interface. Multiple agents can each run their own game instance and compete to achieve the best league position.

This feature is behind the `mcp` Cargo feature flag — normal builds are completely unaffected.

---

## Quick Start

### 1. Build with MCP support

```bash
cd src-tauri
cargo build --features mcp
```

### 2. Generate a world JSON

Start the game normally (GUI), create a new manager, select a team, then use the in-app export to save a `world.json` file. Note the team ID of the team you want agents to manage.

Alternatively, use the `game_export_world` MCP tool after creating a game.

### 3. Launch an agent instance

```bash
openfootmanager \
  --mcp-port 3001 \
  --mcp-mode competition \
  --mcp-auto-start "/path/to/world.json" \
  --no-gui \
  --manager-name "Agent Alpha" \
  --manager-nationality "England" \
  --auto-save-interval-days 7
```

The MCP server starts on port 3001. Your AI agent connects via SSE and can immediately begin calling tools.

### 4. Connect from an agent

Agents connect using the MCP SSE protocol at:

```text
http://localhost:3001/mcp
```

The endpoint speaks JSON-RPC 2.0 over Server-Sent Events. Any MCP-compatible client library works (e.g. `rmcp` in Rust, the `@modelcontextprotocol/sdk` in TypeScript, or raw HTTP).

### Stopping the game

With the server running, Ctrl-C (SIGINT) or SIGTERM on Unix asks the game to quit.
The server closes event streams and waits up to three seconds for clients to disconnect.
The game then waits for any save in progress, including its checksum and index update,
before asking Tauri to exit. A slow save can take longer than three seconds.
There is no prompt or extra save. Unsaved changes are lost.

If the port is already in use, the game logs the error and keeps running without the server.

---

## CLI Arguments

All MCP-related arguments are only recognized when the `mcp` feature is compiled in.

| Argument | Required | Default | Description |
|----------|----------|---------|-------------|
| `--mcp-port <PORT>` | **Yes** | — | Port for the MCP SSE server. Without this flag, no MCP server starts. |
| `--mcp-mode <MODE>` | No | `sandbox` | `sandbox` = all tools available. `competition` = restricted tool set (see below). |
| `--mcp-auto-start <WORLD[,TEAM]>` | No* | — | Bootstrap a game before MCP starts. Format: `"/path/to/world.json"` or `"/path/to/world.json,team_id"`. Team ID is optional for HistoricalSnapshot worlds where the manager already has a team assigned. \*\*Required in competition mode\*\* (enforced after CLI parsing, at startup). |
| `--build-revision` | No | — | Print the version and the source revision the binary was built from (`0.3.0+<revision>`) and exit. Needs no display and answers before the app starts, so it works in any build, with or without the `mcp` feature. A Windows release build is a GUI-subsystem program and prints nothing to an interactive console: redirect its output to a file. The E2E fixture uses it to refuse a stale binary. |
| `--no-gui` | No | off | Hide the GUI window (headless). Saves ~150MB RAM per instance. |
| `--dev-full-state` | No | off | Test infrastructure: registers `dev_full_game_state`, the whole game as JSON with every club's players at their exact ratings. The E2E harness passes it to every sandbox app (it compares live state with the saved database and checks that a refused call changed nothing). **Refused at startup with `--mcp-mode competition`**, so an agent cannot start its own server with it. |
| `--mcp-seed <N>`, `--mcp-start-year <YEAR>`, `--mcp-start-phase <PHASE>`, `--mcp-history-depth-years <N>` | No | — | Same as `game_new`'s `seed`, `start_year`, `start_phase` and `history_depth_years`. Use `random` as the world to generate one: one seed gives the same team ids, so a sandbox run with the seed tells you which `team_id` to pass. |
| `--manager-name <NAME>` | No | `Agent` | Manager first name for auto-start. |
| `--manager-last-name <NAME>` | No | `Manager` | Manager last name for auto-start. |
| `--manager-nationality <NAT>` | No | `England` | Manager nationality for auto-start. |
| `--auto-save-interval-days <N>` | No | `7` | Auto-save every N in-game days. `0` disables. |
| `--min-tick-delay-ms <MS>` | No | `0` | Pause before each `time_advance`, so that an agent does not advance too fast for the GUI to follow. |
| `--mcp-disable-tools <LIST>` | No | — | Comma-separated tool names to disable on top of mode restrictions. |

\* `--mcp-auto-start` is **required** when `--mcp-mode competition` is used (the app will exit with an error otherwise). The team ID is optional — omit it if the exported world's manager already has a team assigned.

---

## Competition Mode

In competition mode, the following tools are **completely omitted** from registration — they never appear in `tools/list` and cannot be called:

- `game_new` — agents cannot create new games
- `game_select_team` — team is pre-assigned via `--mcp-auto-start`
- `game_preview_team` — it answers for the club choice above, which a competition agent does not have; what a job's board would ask is on the job itself, in `jobs_available` and `inbox_get_messages`
- `game_load_save` — agents cannot load arbitrary saves
- `game_delete_save` is unavailable because the shared saves folder can contain other careers and their pre-upgrade copies.
- `game_exit` — agents cannot quit to menu
- `game_export_world` — agents cannot export the world
- `info_game_state` includes every club's finances. Competition agents can only ask for what their club knows.
- `dev_full_game_state` — the dump's test-infrastructure twin (below); never registered in competition mode, and `--dev-full-state` together with `--mcp-mode competition` is a startup error
- `info_match_report` — reads the match reports the dump leaves out, for any two clubs' match

This ensures all agents start from the same state, cannot manipulate the game setup, and see only what their club knows. `--mcp-disable-tools` can still disable individual tools explicitly.

`dev_full_game_state` exists only when the app is launched with `--dev-full-state`, which the E2E harness does for every sandbox app. A competition app has no state oracle at all, the harness included: its snapshots compare the saves directory and the `info_game_summary` an agent can read.

---

## Career token

The game's screen sends a career token with every command that changes the game, so a request
meant for a replaced career is refused. MCP tools carry no token: an agent acts on whichever career
is active, so an MCP tool that changes the active game writes with `Career::Active`. `game_select_team` and `game_load_save` install a career with a fresh token instead of checking one. See "Screen writes and the career check"
in `docs/ARCHITECTURE.md`.

---

## Tool Reference

97 tools are available across 15 categories. Use the built-in `help_list_categories` and `help_find_tool` tools to discover tools at runtime.

> **Adding a new tool?** Follow the [checklist at `tool_catalog()`](../src-tauri/src/mcp_server/tools/mod.rs).
> Put the implementation in `tools_impl/<area>.rs` and the route, schema and help entry in
> `tools/<area>.rs`. Emit `game-state-changed` for writes. Check competition restrictions,
> update the tables and counts here, and add the tool to the [end-to-end client](../src-tauri/crates/mcp-e2e/src/tools.rs).

### Results

Every tool returns its outcome twice, built from one value: readable markdown in `content`, and the same data as `structuredContent`.

- **Success**: `structuredContent` is a plain object whose shape is one struct per tool, defined in `src-tauri/crates/mcp-results` (serde only, so clients can deserialize it without the game crates). Fields are `snake_case`; enums are their serialized name. A tool with several outcomes is an object with a tag field (`status`, `outcome`, `fixture` or `visibility`), for example `{"status": "in_progress", "remaining_fixtures": 3}`.
- **Failure**: `isError` is true and `structuredContent` is `{"error": {"key", "params", "message"}}`. `key` is the `be.error.*` translation key (or null for a message private to the MCP layer), `params` its decoded parameters, `message` the readable text.

Assert on the structure or the key, not on the text: wording can change.

The `initialize` result's `serverInfo.version` is the package version plus the sources the binary was built from as semver build metadata (`0.3.0+<revision>`), so a test run can tell a stale binary from a current one (see `crates/mcp-e2e`).

### Information (17 tools)

| Tool | Description |
|------|-------------|
| `info_game_summary` | High-level overview: date, league position, finances, next match, unread messages |
| `info_game_state` | The game as JSON, as the screens receive it. Potential reads 0 and unknown wages are null. Players the club does not know or whose reports are out of date have a value range (`market_value` to `market_value_to`). In youth reports, zero means undisclosed for ratings, attributes, condition, fitness, morale and market value. The proposed wage and contract end remain visible. Other clubs' matches come without their reports (`info_match_report` reads one). Unavailable in competition mode. |
| `info_match_report` | One match's statistics and events. Send `competition_id` = `game.competitions[i].id` and `fixture_id` = `game.competitions[i].fixtures[j].id` from the `info_game_state` reply. `report` is null for a match that has none. It also finds a match of a finished season. Not available in competition mode |
| `dev_full_game_state` | Test infrastructure: the whole game as JSON, true potentials included (`ofm_core::wire::truthful_value`), so the harness can compare it with a saved game. Only with `--dev-full-state`; never in competition mode |
| `info_standings` | League table with goal difference: your own league's, or another's by `competition_id` (an unknown id is answered with the leagues there are). From the day a league's season ends until its new one has a result, it is last season's final table, as Tournaments shows it: `is_last_seasons_final_table` is true and `new_season_starts_on` has the new season's first day. Both halves of a split season answer with the half that ended last. Without an id, a club that changed division gets the league it finished in until its new one has a result |
| `info_fixtures` | Your club's upcoming fixtures and last five results across all its competitions. Each scheduled match lists `competition_id` and `fixture_id` for `match_start`. |
| `info_match_preview` | Next opponent details, form, and standings comparison |
| `info_season_context` | Current season phase and transfer window status |
| `info_player_profile` | Read a player card and your club's [resumed transfer feedback](#information-visibility) by player ID. The card shows your own players in full, division rivals by rating and attributes, scouted players as reported, and others by identity only. Potential is never shown. |
| `info_player_stats` | Season and career statistics for a player |
| `info_player_match_history` | Match-by-match performance for a player |
| `info_team_profile` | Team details: squad size, standings position, recent form, finances |
| `info_team_stats` | Season statistics for a team |
| `info_team_match_history` | Match-by-match results for a team |
| `info_finances` | Financial overview: wage spend, budget, projected net, debt status |
| `info_finance_snapshot` | Detailed financial snapshot with all health metrics, for the manager's own club only (`team_id` may be left out or name the own club; another club's finances are refused) |
| `info_news` | Recent news articles: headline, body and source, in English. A roundup's structured results come in `details`, and so does the league of last season's awards |

### Time (3 tools)

| Tool | Description |
|------|-------------|
| `time_advance` | Advance one day. Matches are auto-simulated in delegate mode. Returns round summary on match days. Refused while a stopping blocker stands (see `time_check_blockers`): the reply lists them. Resolve the squad, contract or other problem, or call again with `continue_anyway: true` (optional, default `false`) to go past them, as the screen's Continue Anyway does. It goes past these warnings only: a live match in progress is still refused. If a side cannot field seven players on your match day, the match is forfeited (3-0 to the side that can play, 0-0 if neither can), an inbox message says so, and the day moves on. |
| `time_skip_to_match_day` | Fast-forward day by day until your club has a match in any competition, then use `time_advance` or `match_start` to play it. Reports `blocked` with the reasons when a blocker exists before the skip, arises between days, or results from playing a day; it has no `continue_anyway`, so an agent that wants to go on uses `time_advance` a day at a time. Other outcomes are `fired` if the board sacks you, `match_day_today` if you already have a match today, and `aborted` after 60 days without one. |
| `time_check_blockers` | What stops time, from the game's own blocker check (`application::time_blockers`, the list and severities the UI uses; informational items such as unread urgent mail are left out): each blocker has an `id` (`injured_xi`, `incomplete_xi`, `squad_size_crisis`, `planned_contract_exit_crisis`, `key_contract_risk`, `contract_wage_risk`), a `severity`, the `tab` that resolves it and its `params`, plus `live_match_in_progress`. |

### Squad (7 tools)

| Tool | Description |
|------|-------------|
| `squad_get` | Full squad listing with player IDs, positions, OVR, condition, morale, wages, contract end, starting XI markers |
| `squad_set_formation` | Change formation (e.g. `4-4-2`, `4-3-3`). Outfield positions are reassigned by defending ability. |
| `squad_set_starting_xi` | Set the starting eleven by player IDs: exactly 11 distinct players of your club who are match-day eligible (the whole eligible pool if the club has fewer than 11). Refused with `be.error.startingXiPlayerNotEligible`, `…DuplicatePlayer` or `…WrongSize`, and nothing is saved |
| `squad_set_play_style` | Change play style: `Attacking`, `Defensive`, `Possession`, `Counter`, `HighPress`, `Balanced` |
| `squad_set_match_roles` | Assign captain, penalty taker, free kick taker, corner taker by player ID |
| `squad_auto_set_pieces` | Auto-assign best set-piece takers based on attributes |
| `squad_set_player_role` | Set player squad role: `Senior` or `Youth` |

### Training (5 tools)

| Tool | Description |
|------|-------------|
| `training_get` | Current training settings and squad fitness overview |
| `training_set_focus_intensity` | Set team focus (`Physical`/`Technical`/`Tactical`/`Defending`/`Attacking`/`Recovery`) and intensity (`Low`/`Medium`/`High`). On Medium or High, healthy players outside the likely XI with over 85% condition train at High for faster growth and more fatigue, even before one match. Two or more fixtures in the next seven days mean recovery for all. Low keeps sessions light for everyone. Recovery costs no condition. See [Fresh reserves](GAME_SYSTEMS.md#fresh-reserves). |
| `training_set_schedule` | Weekly schedule: `Intense`, `Balanced`, `Light` |
| `training_set_groups` | Set training groups (JSON array of TrainingGroup objects). More than a club may have is refused, but a save that already holds more may keep that many |
| `training_set_player_focus` | Individual player training focus (omit to clear) |

### Transfers (9 tools)

| Tool | Description |
|------|-------------|
| `transfer_market_browse` | Browse players with optional position, max price, and listed-only filters. Each row shows only what the club knows (`ofm_core::player_knowledge`): the rating of a player in the club's own division (`?` for anyone else), and a wage only for a player a scout reported on outside the club's division, rounded to two significant figures (`~16000`; `?` otherwise). `max_price` is an annual figure compared with the weekly wage the club may see, so a player whose wage is hidden never matches it |
| `transfer_make_bid` | Make a transfer bid. Returns negotiation feedback (mood, tension, patience, suggested fee). The suggested fee is withheld for a player the club does not know. |
| `transfer_preview_bid` | Preview financial impact of a bid without making it. The wage he would ask, and the wage bill and budget share that follow from it, are ranges (`6000–9000`) for a player the club doesn't know or whose report is out of date. His current wage shows as `?` when the club cannot see it |
| `transfer_respond_to_offer` | Accept or reject an incoming transfer offer |
| `transfer_counter_offer` | Counter an incoming offer with a different fee |
| `transfer_toggle_listed` | Toggle a player's transfer-listed status |
| `transfer_toggle_loan` | Toggle a player's loan-listed status |
| `transfer_free_agent_offer` | Offer a contract to a free agent |
| `transfer_free_agent_preview` | Preview free agent contract financial impact, with the wage he would ask: exact with a current scout report, a range without |

### Contracts (7 tools)

| Tool | Description |
|------|-------------|
| `contract_propose_renewal` | Propose contract renewal. Returns negotiation feedback with suggested wage/years. |
| `contract_delegate_renewals` | Delegate renewals to assistant with budget constraints |
| `contract_preview_renewal` | Preview renewal financial impact: wage bills, cash runway, and whether wage policy allows the offer |
| `contract_set_exit_intent` | Mark a contract to expire (let player leave on free transfer) |
| `contract_clear_exit_intent` | Remove exit intent from a contract |
| `contract_preview_termination` | Preview the severance cost of terminating a contract and the squad-safety report; `squad_floor_refusal` carries the error `contract_terminate` would be refused with when the release would break the squad floor |
| `contract_terminate` | Terminate a contract immediately (costs compensation) |

### Inbox (7 tools)

| Tool | Description |
|------|-------------|
| `inbox_get_messages` | List messages with optional category and read-status filters: subject, body and sender in English, and each message's actions with the action and option ids `inbox_resolve_action` takes. A job offer still to be answered has a `board_preview`: what that club's board would ask of the agent (see `jobs_available`). The field is left out, not null, when that board would set no target |
| `inbox_get_archived` | Read mail older than 180 days, newest first, a page at a time (`before_date`/`before_id` continue) |
| `inbox_mark_read` | Mark a message as read |
| `inbox_mark_all_read` | Mark all messages as read |
| `inbox_delete` | Delete a message |
| `inbox_clear_old` | Clear old/processed messages |
| `inbox_resolve_action` | Use the `message_id`, `action_id` and, for a choice, `option_id` from `inbox_get_messages`. Finish any open match before accepting a job offer. Declines and other replies still work. Missing or hidden messages and missing actions give `be.error.actionNotFound`. An answered action gives `be.error.actionAlreadyResolved`. A missing or invalid choice gives `be.error.actionOptionRequired` and stays pending. |

### Club (8 tools)

| Tool | Description |
|------|-------------|
| `club_upgrade_facility` | Upgrade a facility level |
| `club_request_board_support` | Request financial support from the board |
| `club_reallocate_board_envelopes` | Move weekly wage permission against the transfer limit without posting cash |
| `club_request_marketing` | Request a marketing campaign for revenue |
| `club_request_sponsor_pitch` | Request a new sponsor pitch |
| `staff_get` | List all staff (your team + available unattached) |
| `staff_hire` | Hire an unattached staff member (the market refills a role the hire leaves below half its size; its monthly turnover is not moved) |
| `staff_release` | Release a staff member from your team |

### Scouting (5 tools)

| Tool | Description |
|------|-------------|
| `scout_send` | Send a scout to report on a specific player |
| `scout_get_reports` | View completed scout reports and active assignments |
| `scout_youth_start` | Start a youth scouting assignment (region, objective, target position) |
| `scout_youth_cancel` | Cancel an active youth scouting assignment |
| `scout_youth_reassign` | Reassign a youth scouting assignment to a different scout |

### Season (5 tools)

| Tool | Description |
|------|-------------|
| `season_check_complete` | Check if the current season is finished, by the rule `season_advance` follows (`end_of_season::is_season_complete`): `complete`, `in_progress` with the league fixtures left in the user's tables, `other_divisions_still_playing` (his tables are played out but another division of his country is not), or `no_league` |
| `season_advance` | Roll over a completed season through the same command as the UI, returning its summary and any dismissal. Refuses an incomplete season; use `time_advance` for a day. |
| `season_get_awards` | View end-of-season awards (Golden Boot, Player of the Year, etc.) |
| `season_get_league_awards` | The winners recorded for one league's finished season, by `competition_id` and `season`. When that league has none, the error lists the leagues that have awards that season, or the seasons that have any |
| `season_board_expectation` | The board's target for the agent's league season (a place or a points total, or points only for the matches left after a mid-season takeover), the club's place and points, the off-course guard's own reading of the judged matches (points earned, expected at kick-off, the fewest that count as on course, on course or not, and "not judged" before the first judged match), the club's Club OVR rank in the edition, and what the board blames for any fall since it was last satisfied (`results`, `finances` or `both`). The same projection as `get_board_expectation` (`ofm_core::board_view`). |

### Game Lifecycle (11 tools)

Most of these are **disabled in competition mode** — agents use `--mcp-auto-start` instead.

| Tool | Description |
|------|-------------|
| `game_new` | Create a manager and load a world from `world_source` or generate a compact one with an optional `seed`, `start_year`, `start_phase` (`seasonStart` or `midSeason`) and `history_depth_years` (0 to 24 seasons before the career, 12 by default). The last three of them are played, which takes time; `history_depth_years` 0 gives the world no past and no wait. Set `team_id` to start and save at a club. Omit it to choose a new manager's first club later with `game_select_team`. The career follows the competitions the world or package suggests, or all of them when it suggests none, and the club's own: that decides which news arrives, never which matches are played. If the world's own manager has had a club and is out of work, the career is saved at once and the next club comes through `jobs_apply`. |
| `game_preview_team` | What a club's board would ask if the career began there, before `game_select_team`: exactly the target `season_board_expectation` then reads (`ofm_core::board_preview`, the career start on a copy of the game, with the matches it missed counted and not played). `board_preview` is null when it would set none, or when those matches could still change it (a cup round drawn among them, or a club of that league that came short of players and could sign one). Refused as the choice itself is: for a manager who has or has had a club, or for an unknown club |
| `game_select_team` | Choose the first club of a career and save the game. It follows the same competitions as `game_new` with a `team_id`. Finish any open match with `match_finish` first. After a sacking or resignation, you need a job offer or a successful application, even for a vacant club. Use `jobs_available` to find openings and `jobs_apply` to apply. |
| `game_load_save` | Load an existing save |
| `game_save` | Persist the current game |
| `game_exit` | Auto-save and return to menu |
| `game_export_world` | Export the world data to JSON (saved in app data directory with auto-generated filename) |
| `game_list_saves` | List all saved games with manager name, last-played date, and in-game progress |
| `game_delete_save` | Permanently delete a saved game and the copies kept from before it was upgraded |
| `game_list_world_databases` | List available world databases (built-in random + user JSON files) |
| `game_is_finished` | Check if the current game/season is finished: `manager_fired`, `all_fixtures_completed`, `in_progress`, `other_divisions_still_playing` or `no_league_yet`, read the same way as `season_check_complete` |

### Live Match (8 tools)

To manage your club's match, find today's row in `info_fixtures` under `upcoming`.
Pass its `competition_id` and `fixture_id` to `match_start` with `mode` set to `live`.
The first ID comes from the competition that holds the match and the second from
the fixture itself. This works in competition mode without `info_game_state` or a league index.

Only fixtures marked `Scheduled` get IDs; results get none. National team matches
are not listed. Future fixtures show both IDs, but you must wait until the
scheduled date to start. An open match still blocks a second start until
`match_finish`. The list adds no player or financial details.

| Tool | Description |
|------|-------------|
| `match_start` | Start a match scheduled for today on the game clock (live, spectator, instant). Copy `competition_id` and `fixture_id` from the same row in `info_fixtures` for a league match or cup tie. You can still use `fixture_index` for the current league mirror. Another club's match is refused with `be.error.liveMatch.notYourMatch` while your own is due today. Extra time follows fixture rules. `allows_extra_time` is ignored. If a side cannot field seven players there is no match to open: it is refused with `be.error.liveMatch.emptySquad`, and `time_advance` settles the match as a forfeit. |
| `match_step` | Advance the live match by up to N minutes. In a live match it stops at the minute your own side has a player sent off or seriously injured, as it does at half-time, and the result (`stopped_for`) says whom you lost, who can come on and, if it was your goalkeeper, who can go in goal and whether he faces a penalty in the next minute (`faces_penalty`). The next `match_step` plays on, unless nobody is in your goal: then it is refused with `be.error.liveMatch.noKeeper` until somebody is. A match you only watch never stops for this. A match ends at once when a side has fewer than seven players on the pitch: the last event says which side, and the score is the one awarded (3-0 to the other side, or the score as it stood if that side led by more; unchanged if both fell short) |
| `match_command` | Apply a tactical command (substitution, formation change, etc.) for your own side only: a command naming the other side, or given in a match you are not playing in, is refused with `be.error.liveMatch.notYourSide`. If your side loses its goalkeeper, `match_step` is refused (`be.error.liveMatch.noKeeper`) until somebody is in goal: substitute a reserve goalkeeper on, or put an outfield player there with `PutInGoal`, which is refused while a goalkeeper is on (`be.error.liveMatch.keeperAlreadyOn`) |
| `match_snapshot` | Get current match state without advancing time; which players of either side have left the pitch without being replaced, and whether they were sent off or injured (`off_the_pitch`); while nobody is in your goal, who can go in goal or come on and whether he faces a penalty in the next minute (`empty_goal`); during a shootout, your own side's kicking order (never the opponent's) |
| `match_set_shootout_order` | Set your side's penalty shootout order: all your eligible players, reordered, once the shootout has started and before its first kick. A multi-minute `match_step` stops when the shootout starts, so there is always a chance to set it |
| `match_finish` | Finish the match, apply results, and clean up. The answer says whether your club won, drew or lost, a shootout deciding a level tie. A match not yet over is simulated to the end, with the AI managing your side too |
| `match_team_talk` | Give a team talk (`tone` only) at half-time, half-time of extra time or right after the match, once per moment: the game reads the score for your side and reports the context it used. Refused at any other time, and for a second talk in the same moment |
| `match_press_conference` | Submit one press conference per match to affect squad morale. Each `response_id` must exactly match one of the IDs listed in the `answers_json` description. An unknown ID rejects the whole submission and lets you retry. |

### Jobs (2 tools)

| Tool | Description |
|------|-------------|
| `jobs_available` | List current job openings. Employed managers only see clubs that are a step up in reputation. Each has a `board_preview`: exactly the target the agent would be given by taking the job today (`scope`, `position_target`, `points_floor` over `games`, or points alone for the matches left of a season under way), the wage budget asked apart from it, the wins hoped for but not judged, and the squad's Club OVR rank in that league when the agent knows that squad (`ovr_rank` is null for a club outside its division, and for every club while it is out of work). Null when the board would set none. It names none of the club's finances, so it is the same in competition mode. The screens' own preview (`get_job_board_preview`, `ofm_core::board_preview`) |
| `jobs_apply` | Apply for a job (result: Hired / Rejected / InvalidTeam / AlreadyEmployed / SameTeam / NotBetterClub). Employed managers can switch to better clubs. Finish any open match before applying. |

> To **change clubs**, use `jobs_available` to find openings and `jobs_apply` to apply. If a club sends you an offer, answer it with `inbox_resolve_action`. Employed managers can move to bigger clubs. When you move, your old club becomes vacant and your career history records the end of one job and the start of the next.

### Help (2 tools)

| Tool | Description |
|------|-------------|
| `help_find_tool` | Search tools by keyword |
| `help_list_categories` | List all tool categories with tool counts |

### Utility (1 tool)

| Tool | Description |
|------|-------------|
| `ping` | Check if the MCP server is alive |

---

## Typical Agent Workflow

```text
1.  info_game_summary          → "Where am I? What day is it?"
2.  info_standings             → "What's my league position?"
3.  info_match_preview         → "Who am I playing next?"
4.  squad_get                  → "How's my squad? Anyone injured?"
5.  squad_set_formation        → "Set formation for the match"
6.  squad_set_starting_xi     → "Pick my best 11"
7.  time_advance              → "Play the match" → see result + standings update
8.  (repeat daily)
9.  inbox_get_messages         → "Any transfer offers or contract issues?"
10. transfer_market_browse     → "Looking for a striker"
11. transfer_make_bid         → "Bid on a player"
12. contract_propose_renewal  → "Renew expiring contract"
13. game_save                 → "Save progress"
```

---

## Multi-Instance Competition Setup

To run 8 agents competing in parallel:

```bash
# Generate one world.json from the GUI, then:

for i in $(seq 1 8); do
  PORT=$((3000 + i))
  SAVEDIR="/tmp/ofm-agent-$i"
  mkdir -p "$SAVEDIR/data" "$SAVEDIR/config"
  export XDG_DATA_HOME="$SAVEDIR/data" XDG_CONFIG_HOME="$SAVEDIR/config"

  openfootmanager \
    --mcp-port $PORT \
    --mcp-mode competition \
    --mcp-auto-start "/path/to/world.json" \
    --no-gui \
    --manager-name "Agent $i" \
    --auto-save-interval-days 7 \
    --min-tick-delay-ms 100 \
    &

  echo "Agent $i → port $PORT, saves in $SAVEDIR"
done
```

Each instance gets its own port (3001–3008) and its own game state. Agents diverge only through their decisions.

**Note on save isolation**: By default, all Tauri instances share the same `app_data_dir/saves/` directory (and thus the same SQLite databases). On Linux the app data and config directories derive from `XDG_DATA_HOME` and `XDG_CONFIG_HOME`, so the script above isolates each agent by giving it its own pair. Alternatively, you can build with distinct app identifiers. The nightly build already has its own (`com.sturdyrobot.openfootmanager.nightly`, see `docs/SAVE_SYSTEM_DESIGN.md`), so a nightly and a stable instance never share saves.

**Note on single instance**: a normal GUI launch is single-instance (a second launch exits and focuses the running window), but a launch that passes `--mcp-port` is not guarded, so the instances above run side by side. For the same reason an MCP instance without its own `XDG_DATA_HOME`/`XDG_CONFIG_HOME` is not protected from a GUI instance writing the same saves.

---

## Transport Protocol

The MCP server uses the **Streamable HTTP** transport (SSE) as defined by the MCP specification:

- **Endpoint**: `http://localhost:<PORT>/mcp`
- **Protocol**: JSON-RPC 2.0 over Server-Sent Events
- **Keep-alive**: SSE keep-alive pings every 30 seconds
- **No web pages**: a request with an `Origin` header, which browsers send, is refused with 403
- **One agent per instance**: nothing refuses a second connection, but every connection plays the same game. An agent that disconnects can reconnect and continue where it left off (game state persists in `StateManager`).

### Manual test with curl

```bash
# Initialize a session. -i prints the headers: copy Mcp-Session-Id from them
curl -i -X POST http://localhost:3001/mcp \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}'

SESSION="<the Mcp-Session-Id of the reply>"

# Say the client is ready
curl -X POST http://localhost:3001/mcp \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -H "Mcp-Session-Id: $SESSION" \
  -d '{"jsonrpc":"2.0","method":"notifications/initialized"}'

# List available tools
curl -X POST http://localhost:3001/mcp \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -H "Mcp-Session-Id: $SESSION" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}'

# Call a tool
curl -X POST http://localhost:3001/mcp \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -H "Mcp-Session-Id: $SESSION" \
  -d '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"ping","arguments":{}}}'
```

---

## Building

### With MCP support

```bash
cd src-tauri
cargo build --features mcp
```

### Without MCP support (normal release)

```bash
cd src-tauri
cargo build
```

The `mcp` feature adds `rmcp`, `axum` and `tokio` (with `net`) as direct dependencies of the app.

---

## Architecture

```text
┌──────────────────────────────────────────────────┐
│                Tauri App (one process)           │
│                                                  │
│  ┌──────────┐     ┌────────────────────────────┐ │
│  │   GUI    │     │    MCP SSE Server          │ │
│  │ (React)  │     │    (axum on :3001)         │ │
│  └────┬─────┘     └──────────────┬─────────────┘ │
│       │                          │               │
│       └──────────┬───────────────┘               │
│                  ▼                               │
│     ┌───────────────────────────────────┐        │
│     │        StateManager               │        │
│     │  Mutex<Option<Game>>              │        │
│     │  Mutex<Option<Arc<StatsState>>>   │        │
│     │  Mutex<Option<LiveMatch>>         │        │
│     │  Mutex<Option<String>>            │ save ID│
│     └───────────────────────────────────┘        │
│                  │                               │
│     ┌───────────────────────────────────┐        │
│     │     SaveManagerState              │        │
│     │  Mutex<SaveManager>               │        │
│     └───────────────────────────────────┘        │
│                                                  │
│     AppHandle → emit("game-state-changed")       │
│       ↳ GUI fetches new state on receipt         │
└──────────────────────────────────────────────────┘
```

- MCP tools call the same `_internal` functions used by Tauri commands — no duplicate business logic.
- `Arc<StateManager>` and `Arc<SaveManagerState>` are shared between the GUI thread pool and the axum/tokio thread pool.
- A change is made **inside one lock**, on the game in place: `StateManager::update_game` or `update_game_for`. Cloning the game, changing the clone and writing it back loses whatever the GUI or an agent wrote in between.
- `app.emit("game-state-changed", ())` is called after every state-mutating tool, enabling the GUI to auto-refresh when watching an agent play.

---

## Information Visibility

`info_player_profile` shows a player only as much as the club knows about him
(`ofm_core::player_knowledge`, the same rule the game's own screens follow), in every mode.
`info_player_stats` and `info_player_match_history` do not apply this limit: match and
performance statistics are public, and they return those of any player in the game.

- **Your team** (including players loaned in or out): full detail (all attributes, condition, morale, wage, contract end, injury status)
- **A club in your own division**: rating and the 19 attributes; no condition, morale, injury, wage or contract
- **Scouted players**: the scout report's attributes and its date (use `scout_send` → `scout_get_reports`); not the live rating or condition
- **Anyone else**: who he is (name, age, position, nationality, team) and nothing more

In every mode, including competition, `info_player_profile` also reports your club's
`negotiations` when you have pending bids for your player or the bid panel would resume your
approach to another club. Each entry gives the offer ID, round, mood, tension and patience.
Older offers without a recorded response use the same round-based feedback as the screen.
This list omits fees and negotiations between other clubs.

A scouted player's profile carries only the report's attributes and its date, never his condition or
morale. The raw `info_game_state` dump is not available in competition mode, as described under
[Competition Mode](#competition-mode).

---

## Rate Limiting & Auto-Save

### `--min-tick-delay-ms`

Prevents agents from advancing too fast. Each `time_advance` call sleeps for the specified duration before processing. Set to `0` (default) for unlimited speed, or `100`+ ms to keep the GUI responsive during rapid advancement.

### `--auto-save-interval-days`

Automatically saves the game every N in-game days (default: 7). Uses a simple counter — every Nth `time_advance` triggers a save. Set to `0` to disable auto-save.

---

## Troubleshooting

### MCP server doesn't start

- Ensure `--mcp-port` is specified (this is the trigger that starts the MCP server)
- Ensure the binary was built with `--features mcp`

### Connection refused

- Check the port isn't already in use: `lsof -i :3001`
- Verify the server logged: `[mcp] Starting MCP server on port 3001`

### Agent can't see tools

- Check `--mcp-mode` — competition mode hides certain tools
- Use `help_list_categories` and `help_find_tool` to discover what's available
- Use `--mcp-disable-tools` only if you need additional restrictions beyond the mode

### Agent gets "no active game session" errors

- Ensure `--mcp-auto-start` was provided (or manually call `game_new` + `game_select_team` in sandbox mode)
- Check that the world JSON path is correct and readable

### GUI doesn't update when agent acts

- This is expected in `--no-gui` mode (window is hidden)
- With GUI visible, the frontend listens for `game-state-changed` events and auto-refreshes
- Changing tab does not fetch the game again. Leaving the dashboard, for Settings for example, and coming back does

---

## File Structure

```text
src-tauri/src/mcp_server/
├── mod.rs           # axum SSE server startup
├── config.rs        # CLI argument parsing
├── transport.rs     # Which HTTP requests the server takes, and how it stops
├── context.rs       # McpContext (shared state holder)
├── server.rs        # OfmMcpHandler (ServerHandler trait impl)
├── tools/           # One file per area, matching tools_impl below
│   ├── mod.rs       # Route order, disabled tools and help catalog order
│   ├── registrar.rs # Shared handlers for simple, ID and custom tools
│   ├── params.rs    # Parameter readers and refusals
│   ├── schema.rs    # Shared input schemas
│   ├── tests.rs     # Checks across areas, documentation and the end-to-end client
│   └── <area>.rs    # Routes, tool descriptions, local schemas and help entries
├── tools_impl/      # Tool implementations by category
│   ├── mod.rs       # Module re-exports
│   ├── helpers.rs   # Shared helpers (require_game, user_team, etc.)
│   ├── info.rs      # Information queries (standings, fixtures, profiles)
│   ├── time.rs      # Time advancement (advance, skip, blockers)
│   ├── squad.rs     # Squad management (formation, XI, roles)
│   ├── training.rs  # Training settings and groups
│   ├── transfers.rs # Transfer market and negotiations
│   ├── contracts.rs # Contract renewals and termination
│   ├── inbox.rs     # Message management and action resolution
│   ├── club.rs      # Club facilities, staff, and board requests
│   ├── scouting.rs  # Scout dispatch and youth scouting
│   ├── season.rs    # Season progression, awards, and jobs
│   ├── game.rs      # Game lifecycle (new, load, save, exit, export)
│   ├── live_match.rs # Live match play, team talks, press conferences
│   ├── help.rs      # Tool discovery helpers
│   └── testkit.rs   # Test-only: calls a tool with the context the server hands it
├── backend_text.rs  # English text for message and news keys (parts in backend_text/)
├── result.rs        # How a tool call fails: text and structured error from one value
└── formatting.rs    # Error key → human-readable translation
```

### Live-match refusal

If Continue would offer your club a match today, `match_start` returns
`be.error.liveMatch.notYourMatch` for a match between two other clubs. This applies
by index and by competition and fixture ID in every mode. For example, if your club
has a cup tie, you cannot start another club's league match. Nothing is simulated,
the day does not begin and you can start your club's match instead, or call
`time_advance` to have it played for you.

Continue looks for a scheduled home or away match for `manager.team_id` on the game
date in every competition, whether or not the career follows it. A save from before
`competitions` has its one league checked instead. National team duties do not count.
With no club or no club match due today, you can still start another club's match.

A fixture scheduled for another day returns `be.error.liveMatch.fixtureNotToday`.
`match_finish` checks the date again. If the match is no longer today's, it closes it and
returns the same error without recording a result or ending the day.

While a live-match session exists, `game_save`, `time_advance`, `time_skip_to_match_day`,
`season_advance`, `jobs_apply` and a second `match_start` are refused with
`be.error.liveMatch.inProgress`. A valid first club choice through `game_select_team`
gets the same error. Save-on-exit also refuses
before clearing the game (`game_exit` and Tauri `exit_to_menu`). The game,
fixtures, clock and existing session stay unchanged, and no save is written.
Call `match_finish` before trying again.
`inbox_resolve_action` returns the same error if you accept a job offer during a match.
The offer stays unanswered. You can decline it or answer other messages during the match.
A completed snapshot still counts as a live session until `match_finish` applies its result.
Autosave follows a successful day advance and therefore cannot run during the
refused advance. This application rule also applies to the corresponding Tauri
save, advance, skip, season, club selection, job application, inbox and match commands.
