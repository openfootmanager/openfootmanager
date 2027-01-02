# Architecture

OpenFoot Manager is a desktop football management simulation built with **Tauri** (Rust backend) and **React** (TypeScript frontend). This document describes the project structure, key architectural decisions, and how the pieces fit together.

---

## Technology Stack

| Layer | Technology | Purpose |
|-------|-----------|---------|
| **Desktop shell** | Tauri v2 | Native window, IPC, file system access |
| **Backend** | Rust | Game logic, simulation, persistence |
| **Frontend** | React + TypeScript | UI rendering, user interaction |
| **Styling** | Tailwind CSS | Utility-first CSS framework |
| **State (frontend)** | Zustand | Lightweight stores for game and settings |
| **i18n** | i18next + react-i18next | Internationalization (see the [supported locale registry](../src/i18n/index.ts)) |
| **Build** | Vite | Frontend bundler and dev server |

---

## Project Structure

```
openfootmanager/
├── src/                          # Frontend (React + TypeScript)
│   ├── components/               # Reusable UI components
│   │   ├── match/                # Match day sub-components
│   │   └── ui/                   # Design system primitives (Badge, ThemeToggle)
│   ├── context/                  # React contexts (ThemeContext)
│   ├── i18n/                     # Internationalization config + locale files
│   │   └── locales/              # Translation resources for the supported locales
│   ├── lib/                      # Shared utilities (helpers.ts, countries.ts)
│   ├── pages/                    # Route-level pages
│   ├── services/                 # Frontend Tauri/invoke wrappers
│   ├── store/                    # Zustand stores (gameStore, settingsStore)
│   ├── utils/                    # Frontend helpers and i18n adapters
│   ├── App.tsx                   # Router setup
│   └── main.tsx                  # Entry point
├── src-tauri/                    # Backend (Rust + Tauri)
│   ├── src/
│   │   └── lib.rs                # Tauri commands, app setup, settings
│   ├── crates/
│   │   ├── domain/               # Pure data types (no logic)
│   │   ├── engine/               # Match simulation engine
│   │   ├── ofm_core/             # Game logic, state, turn processing
│   │   └── db/                   # Save/load persistence
│   ├── data/                     # External definition files (names, teams JSON)
│   └── databases/                # Bundled world database files
├── docs/                         # Documentation
├── public/                       # Static assets
└── images/                       # Branding assets
```

---

## Crate Architecture

The Rust workspace holds seven packages — four library crates, two binaries, and the Tauri
application itself — with these dependency boundaries:

Listed rather than drawn, because the previous box diagram put `engine` on top of `domain` — the
one edge this codebase forbids — and put `db` below `ofm_core`, which is backwards. Each arrow
below is a `path` dependency in that crate's own `Cargo.toml`, and
`src-tauri/tests/architecture.rs` fails the build if the two leaves ever gain one.

```text
  Tauri commands          src/commands/, src/application/, src/mcp_server/
                          → domain, engine, ofm_core, db

  db                      SQLite persistence
                          → domain, ofm_core

  ofm_core                game logic, state, turn processing
                          → domain, engine

  engine                  match simulation          → nothing in this workspace
  domain                  pure data types           → nothing in this workspace

  ofm-cli                 standalone CLI binary     → ofm_core
  sim-bench               balance benchmark harness → engine
  season-harness          multi-season invariant gate → domain, ofm_core
```

Two things about this graph are worth stating plainly, because both have been documented backwards
before:

- **`engine` and `domain` are independent leaves.** Neither depends on anything else in the
  workspace — `engine`'s only dependencies are `log`, `rand` and `serde`. `engine` in particular
  does *not* sit on `domain`; see "Engine Isolation" below for why that is deliberate.
- **`db` depends on `ofm_core`, not the other way round.** Persistence sits *above* game logic
  here. That is a layering inversion against how the crates are usually described, and it is
  recorded because it is true, not because it is the intended design.

### `domain` — Pure Data Types

Contains only structs and enums with no game logic. All other crates depend on it.

- **`player.rs`** — `Player`, `PlayerAttributes` (19 attributes), `Position`, `PlayerTrait` (20 traits), `PlayerSeasonStats`, `Injury`, `TransferOffer`
- **`team.rs`** — `Team`, `PlayStyle`, `TrainingFocus`, `TrainingIntensity`, `TrainingSchedule`, `TeamColors`
- **`staff.rs`** — `Staff`, `StaffRole` (4 roles), `CoachingSpecialization` (7 specializations), `StaffAttributes`
- **`manager.rs`** — `Manager`, `ManagerCareerStats`, `ManagerCareerEntry`
- **`league.rs`** — `League`, `Fixture`, `StandingEntry`, `MatchResult`, `GoalEvent`
- **`message.rs`** — `InboxMessage`, `MessageCategory` (15 categories), `MessagePriority`, `MessageAction`, `ActionType`
- **`news.rs`** — `NewsArticle`, `NewsCategory` (8 categories), `NewsMatchScore`

**Design decision**: Domain types use `#[serde(default)]` extensively on newer fields for backward compatibility with old save files.

### `engine` — Match Simulation

Self-contained simulation engine, deliberately **decoupled from `domain`**. Defines its own mirror types (`PlayerData`, `TeamData`, `Position`, `PlayStyle`) so it can be tested and evolved independently.

See [MATCH_SIMULATION.md](MATCH_SIMULATION.md) for full details.

- **`engine.rs`** — Instant full-match simulation (`simulate_with_rng()`, which draws from the generator it is handed). Reached only by the tools now — `sim-bench` and the `sim_lab` command — since every club fixture goes through `live_match`
- **`live_match.rs`** — Step-by-step `LiveMatchState` with phase management, commands, substitutions. The path every club match takes, watched or not. Fixtures missed before the career, and national-team fixtures, use their own cheaper models
- **`ai.rs`** — AI manager decisions (`AiProfile`, `ai_decide()`)
- **`types.rs`** — Engine-specific data types and `MatchConfig`
- **`event.rs`** — `MatchEvent` + `EventType` (22 variants)
- **`report.rs`** — `MatchReport`, `TeamStats`, `PlayerMatchStats`, `GoalDetail`

### `ofm_core` — Game Logic

The core game loop — ties domain, engine, and all game systems together.

- **`game.rs`** — `Game` struct (the root game state: clock, manager, teams, players, staff, messages, news, league)
- **`clock.rs`** — `GameClock` with date tracking and day advancement
- **`state.rs`** — `StateManager` with `Mutex<Option<Game>>` and `Mutex<Option<LiveMatchSession>>` for thread-safe Tauri access
- **`turn.rs`** — Day processing: match simulation, domain↔engine conversion, stats application, news generation
- **`training.rs`** — Training system: attribute gains, condition management, staff bonuses, fitness warnings
- **`schedule.rs`** — Round-robin league schedule generation (circle method)
- **`generator.rs`** — World generation: name/team definition loading, player/staff/team creation
- **`live_match_manager.rs`** — `LiveMatchSession` wrapping the engine's `LiveMatchState` with RNG, AI profiles
- **`messages.rs`** — Inbox message generation (welcome, match previews/results, board directives, etc.)
- **`job_offers.rs`** — Vacancy-backed job opportunities, direct applications, offer responses, and offer expiry
- **`firing.rs`** — Board warning/firing flow and managerial-change dismissal news
- **`ai_hiring.rs`** — AI manager seeding, vacancy aging, and delayed replacement hires
- **`board_objectives.rs`** — Board objective messages and objective tracking
- **`news.rs`** — News article generation (match reports, league roundups, standings, season previews, managerial appointments)

### `db` — Persistence

Save/load functionality:

- **`save_manager.rs`** — Save slot orchestration, load/save flows, and round-trip tests
- **`game_persistence.rs`** — `Game` serialization/deserialization between runtime state and storage records
- **`repositories/`** — SQLite repositories for saves, metadata, news, and related persistence records
- Persistence policy: repository queries use static SQL with bound parameters for runtime values, and save writes are committed transactionally to avoid partial persistence.

---

## State Management

### Backend State

The `StateManager` (in `ofm_core/state.rs`) holds the active game and live match session behind `Mutex` locks:

```rust
pub struct StateManager {
    pub active_game: Mutex<Option<Game>>,
    pub live_match: Mutex<Option<LiveMatchSession>>,
}
```

This is registered as Tauri managed state and accessed by all commands via `State<StateManager>`.

**Key pattern**: Commands acquire the mutex, clone the `Game` for return, and release the lock. Mutations happen inside the lock scope.

### Screen writes and the career check

A request a screen sends can arrive after another career has been installed (a load, a new game,
an agent switching careers). So every screen command that changes the active game carries the
career token the screen was given, and the check is made **inside the write**:

- `Game::career_token` is stamped by `install_career` (from `StateManager::next_career_token`, never
  repeated, never 0) and travels to the screen with the game. It is not saved. A live match carries
  its career's token too (`LiveMatchSession::career_token`).
- `ofm_core::state::Career` is `Active` (an agent or in-process caller acting on whichever career is
  open) or `Token(u64)` (a screen). `StateManager::update_game_for(career, f)` runs `f` only if the
  token is the active game's, under the same lock, and otherwise returns `be.error.careerChanged`.
  `mutate_active_game_for` (commands) and `persist_active_game` take a `Career` the same way.
- Screen commands take `career_token: u64` and pass `Career::Token(..)`. **MCP tools pass
  `Career::Active`**: an agent acts on the active career by definition and holds no token.
- On the frontend `invokeForCareer` (`src/services/careerInvoke.ts`) adds `careerToken` from the
  store's game to every command in `SCREEN_WRITE_COMMANDS`.

Enforced by tests, not convention: `src-tauri/tests/screen_writes.rs` fails if production code calls
`update_game`, `set_game` or `clear_game` outside the two places that install or close a career,
or if a `#[tauri::command]` writes for `Career::Active`; and
`src/services/careerInvoke.architecture.test.ts` fails if the TypeScript list differs from the Rust
commands that take a `career_token`, or if any source calls one of them with a bare `invoke`.

### Frontend State

Two Zustand stores:

- **`gameStore`** — Active game state (`GameStateData`), manager info, `hasActiveGame` flag. Updated after every Tauri command that returns game state.
- **`settingsStore`** — `AppSettings` (theme, language, currency, match preferences). Loaded once on Settings page mount, persisted via Tauri commands.

---

## Tauri Command Interface (IPC)

All frontend↔backend communication goes through Tauri's `invoke()` mechanism. Commands are defined in `src-tauri/src/lib.rs` and registered in the Tauri builder.

Manager awards in `get_season_awards`, `advance_to_next_season`, `get_league_season_awards` and
`Game.world_history` carry `win_rate` as a percentage or null before the first match. Awards news
omits `managerWinRate` in that case. A played season without a win still has a rate of zero.

Each match in the `results` of an advance (`AdvanceMatchResult`) carries `user_result`: `win`, `draw`
or `loss` for the user's club, a shootout decided, or null for a match it did not play.

Each competition in a `Game` sent to the screens carries `edition_status` (`not_started`, `running`
or `finished`, `ofm_core::end_of_season::EditionStatus`), worked out as it is written and never
saved: a league by its league matches, anything else by every match it has, friendly cups and World
Cup qualifying included. `get_competitions_view` carries it too, and the overview in Tournaments
shows it. `Game.league`, the legacy mirror, has none.

### Where a screen gets a rule's answer

The backend works out every rule of the game, and a screen only shows the answer: it never keeps a
second copy of the rule, not even one that agrees today. Where the answer goes depends on what it is:

- **A plain number or list** (the longest loan, the days a schedule trains, what a trait asks) is a
  constant next to the rule that reads it. `src-tauri/tests/wire_types.rs` writes it to
  `src/store/generated/GameRules.ts`, and the screen imports it from there.
- **A verdict about one thing the screens already receive** is a field on that thing as it is written
  for the screens (`ofm_core/src/wire.rs`), worked out while writing and never saved: a competition's
  `edition_status`, a player's `renewal_talks_blocked` and `latest_loan_end`, an article's
  `awards_season`. It must not tell more about a player than the club knows of him
  (`ofm_core::player_knowledge`).
- **A verdict about the club or the manager** is a field on the answer of the command the screen
  already asks: `season_context.transfer_window.deals_register_on`, or `sponsor_pitch_refusal` in the
  previews of `get_finance_snapshot`.

One small rule does not need a command of its own.

### Game Lifecycle Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `advance_one_day` | career_token | `{action, game, date, results}`, plus `blockers` when `action` is `blocked` and `auto_save_error` when the week's save failed | Process one day. Returns `match_day` without advancing when the user's club plays today, `blocked` when a blocker stands, `fired` when the board sacks the manager during the day, else `advanced`. Has no employment check, so it is how an unemployed manager moves time on. Saves the career when the day starts a new week and Auto-Save is on. Refused while a live match is in progress |
| `advance_to_next_season` | career_token | `{game, summary}`, plus `action: "fired"` when the rollover sacks the manager | Run the end of season (`ofm_core::end_of_season::advance_to_next_season`): the season summary, the board's verdict, then old mail to the archive. Refused with `be.error.seasonNotComplete` until every league table of the user's own country, the divisions below included, has finished (`is_season_complete`, which the screens read as `season_context.season_complete`), and while a live match is in progress |
| `check_blocking_actions` | — | the blockers, as a JSON list | The blockers that would stop an advance today, asked before a Continue and, for the dashboard's alerts about the eleven, whenever the game's `revision` moves (`application::time_blockers::stopping_blockers`); changes nothing |
| `get_followed_division` | career_token | `League` or null | The league table, in order, of the club the manager follows: his club, or the last one he managed while out of work (`end_of_season::user_division`). Null for a manager who has never had a club |
| `get_season_awards` | — | `SeasonAwards` | The season's award races within the followed division (`season_awards::user_division_season_awards`); empty for a manager who has never had a club |
| `get_saves` | — | `Vec<SaveEntryView>` | The save index, read from disk, each save with the in-game date it has reached and the days since its career started. Both are null for a save whose file cannot be read just now |
| `get_active_save_id` | — | `Option<String>` | The id of the save the active career writes to, or null |
| `delete_save` | save_id | `bool` | Delete a save and the copies kept from before it was upgraded; false when no save has that id. Deleting the active career's save also forgets it as the active save, so the career in memory no longer writes to it |
| `list_world_databases` | — | `Vec<WorldDatabaseInfo>` | Scan for available world databases |
| `start_new_game` | first_name, last_name, dob, nationality, startup_options?, world_source?, competition_definitions_json?, package_ids?, on_progress (a `Channel<MissedDaysProgress>`) | `Game` | Create the manager and generate or load the world, with no club chosen yet. The world is given the seasons before the career (`startup_options.historyDepthYears`, twelve by default): the last three are played (`ofm_core::history::give_the_world_a_past`), and `on_progress` receives `{days_played, days}` after each of their match days, or nothing when the world gets no past |
| `validate_manager_dob` | dob, start_year, start_phase | `Option<String>` | The translation key of what is wrong with a manager's date of birth on the day a generated-world career opens (1 June in a World Cup summer, else 1 July, plus 120 days mid-season), or null. The one age rule `start_new_game` applies; the create-manager form shows the answer. A historical package can set its own opening date, so `start_new_game` still has the last word |
| `select_team` | team_id, followed_region_ids?, followed_competition_ids?, on_progress (a `Channel<MissedDaysProgress>`) | `Game` | Put the manager in charge of a club and open the career (`ofm_core::career::begin_career`). When both lists are left out, the career follows what the world suggests. The club matches dated before the opening day are played first, and `on_progress` receives `{days_played, days}` after each of those days, or nothing when none was missed. Then: the chosen club's region and competitions are always followed, plus the regions and competitions named here. Saves the career at once, into the loaded save or a new one, and installs it. An unknown club gives `be.error.teamNotFound`. An open match gives `be.error.liveMatch.inProgress` before any save or change to the career |
| `get_active_game` | — | `GameStateData` | Get current game state |
| `get_career_stage` | — | `awaitingClub` \| `unemployed` \| `employed` | Decided in Rust (`career_stage`): a manager with no club who has never held one is awaiting a club, so the menu and dashboard send them to team selection; a sacked manager stays on the dashboard |
| `advance_time` | career_token | `Game` | Advance one day |
| `advance_time_with_mode` | mode, career_token | `{action, game?, snapshot?}` | Advance with `live`, `spectator`, `instant` or `delegate`. Returns `live_match` when the user's match is opened, `fired` when the board sacks the manager during the day, else `advanced`. An unknown mode leaves the day unchanged. `cup_round_summaries` has the day's ties in the user's cups, each with its round's stored `round_name` and its `round_stage`, as in `get_competitions_view`; `finish_live_match` answers with them too |
| `skip_to_match_day` | career_token | `{ action, game, days_skipped, results }`, plus `blockers` when `action` is `blocked`, and `reached_match_day` and `date` when it is `arrived` | Fast-forward to a day with a match in any competition, stopping before it. The screen can confirm existing warnings before the skip starts. Returns `blocked` after a day that brings a blocker or before advancing a later day if one now stands, `fired` if the board sacks the manager, or `arrived` on the match day or at the 60-day limit. |
| `get_league_season_awards` | career_token, competition_id, season | `HistoricalSeasonAwardsRecord` or null | The award winners recorded for one league's finished season, by the league's own season number. Every league's are kept when its season rolls over (`end_of_season::league_awards`); null when none are recorded |
| `save_game` | career_token | — | Persist current game |
| `load_game` | save_id, on_progress (a `Channel<MissedDaysProgress>`) | `string` | Load a saved game as the active career, and return its manager's name. Matches the save missed are played first, and `on_progress` receives `{days_played, days}` after each day that held one, then the full count, or nothing when no club match was missed |
| `get_unread_save_files` | only_uncompared? | `string[]` | All pending file names from the last listing, or only those read but still awaiting comparison when requested (#1617) |
| `get_bytes_kept_from_before_upgrades` | save_id | `number` or null | How many bytes are kept of a career from before it was upgraded, or null when nothing is, or an error when nobody can tell. A delete takes those copies too, and its confirmation says so (#1704) |
| `exit_to_menu` | — | — | Save and clear active game |

### Match Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `apply_team_talk` | tone, career_token | per player, the morale change (`player_id`, `new_morale` and the rest) | Give a team talk at half-time, at half-time of extra time, or after the user's match (a result dated today or yesterday). The game works out whether the side is winning, losing or drawing from the score. An unknown tone leaves the talk available. Each moment takes one talk: a second is refused with `be.error.teamTalk.alreadyGiven`, and any other time with `be.error.teamTalk.notAtABreak`. In a live match the new morale reaches the players at once |
| `submit_press_conference` | answers, career_token | `{game, morale_delta}` | Answer the post-match press conference: moves the morale of named players and the squad, and files a news article on the user's last completed match. An unknown response ID rejects the entire submission. One per match (`be.error.liveMatch.pressConferenceAlreadyHeld`); every named player must be at the user's club (`be.error.playerNotInSquad`), and the club must have a completed match (`be.error.liveMatch.noCompletedMatch`). The team and score come from the game, never from the caller |
| `start_live_match` | fixture_index, mode, allows_extra_time, competition_id, fixture_id, career_token | `MatchSnapshot` | Start a match in `live`, `spectator` or `instant` mode. Unknown modes are refused. Omitting either `competition_id` or `fixture_id` returns `be.error.liveMatch.fixtureNotFound` |
| `step_live_match` | minutes, career_token | `Vec<MinuteResult>` | Advance simulation by up to N minutes: a batch ends early at a break, at the finish, and at the minute the manager's side loses a player. Refused with `be.error.liveMatch.noKeeper` while a side has nobody in goal |
| `apply_match_command` | command, career_token | `MatchSnapshot` | Send a tactical command |
| `auto_select_match_eleven` | career_token | `MatchSnapshot` | Before kick-off, field the eleven the match-day rule picks for the user's side, each player in his slot (`LiveMatchSession::field_best_eleven_before_kick_off`): the best for each slot at his rating there times his condition, from those who may play today. The slots are the match's, a moved one as it was moved. The saved eleven is left alone, as with a swap. Refused with `be.error.liveMatch.preMatchSwapTooLate` once the match has kicked off |
| `get_match_snapshot` | — | `MatchSnapshot` | Get current match state |
| `get_live_player_status` | — | `LiveClubStatus` | The matchday eleven and bench of the user's club (not every player at the club), by player id: each one's live condition (band, word, tone) and his own morale (a player, not a club-wide value). A player the club holds no morale record for is left out, so callers must handle a missing id. Empty when the user only watches |
| `get_roles_after_substitutions` | `swaps: {playerOffId, playerOnId}[]` | `(PlayerRole \| null)[]` | The role each of the user's lined-up substitutions would leave its substitute with, in the order they would be made (a later swap meets the state the earlier ones leave: a keeper already come on is in goal for the next), as the session's substitution would leave him (the vacated slot decides it); asks, changes nothing. `null` for a swap the substitution would refuse and for each after it, since a plan stops at its first refusal; `be.error.noActiveLiveMatch` when the user is not playing in the match |
| `get_live_match_user_side` | — | `"Home" \| "Away" \| null` | The side the user manages in the match in progress, or `null` for one they only watch (a spectator match, or one between two other clubs). The snapshot does not say; the match screen asks it when it joins a match it did not start |
| `finish_live_match` | career_token, home_team_id?, away_team_id? | `{game, round_summary, cup_round_summaries, fired, user_result}` | Apply results and clean up. `fired` says that the board sacked the manager that day. `user_result` is `win`, `draw` or `loss` for the club the user managed when it was played (`ofm_core::match_outcome`, a shootout deciding a level tie), or null for a match between two other clubs; the post-match screen, the round digest and the press conference read it. A screen names the two clubs of the match it saw, home and away: the finish is refused with `be.error.noActiveLiveMatch`, and the match in progress left alone, when that match is between a different pair of clubs or the same two the other way round. That is all the check tells apart: another fixture between the same home and away clubs would pass it, since a snapshot carries no fixture or session id. With either club missing, whichever match is in progress is finished (the MCP tool's behaviour) |

### Team Management Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `set_starting_xi` | player_ids, career_token | `Game` | Save the user's starting eleven, slot by slot. Refused before anything changes unless every player is eligible on match day, none appears twice and the list holds 11 (or every eligible player when there are fewer) (`match_day_eligibility::validate_starting_xi`). Player roles are then reconciled with the new slots, and a match waiting at kick-off takes them |
| `bench_starter` | player_id, career_token | `Game` | Send a starter to the bench and save the eleven: whoever fills his slot best today among the healthy who may play and have no slot comes in (`tactics_lineup::eleven_with_a_starter_benched`, the rule the match uses to replace a starter who is hurt), and everyone else keeps his slot. Refused with `be.error.liveMatch.playerNotInStartingXi` when he does not start and `be.error.nobodyToComeIn` when nobody is left. Saved as `set_starting_xi` saves |
| `set_player_role` | player_id, role?, career_token | `Game` | Set or clear (`role` null) a player's tactical role. The role must suit the slot he fills (in a match waiting at kick-off, the slot a swap moved him to), or his natural position when he is not in the eleven: `be.error.roleNotValidForPosition`, `be.error.invalidPlayerRole`, `be.error.playerNotOnTeam`. A match waiting at kick-off takes the role on a best-effort basis |
| `set_tactics_phase` | build_up_style?, width?, tempo?, defensive_line?, pressing_intensity?, defensive_shape?, marking_style?, counter_press_duration?, break_speed?, career_token | `Game` | Set the user's phase dials. A dial left null is unchanged. A value a dial does not know is `be.error.unknownTacticsValue`, and no dial changes |
| `set_team_match_roles` | match_roles, career_token | `Game` | Replace the captain, vice-captain and penalty, free-kick and corner takers as sent. The ids are not checked against the squad |
| `auto_select_set_pieces` | player_ids | `AutoSetPieces` | The captain and set-piece takers the match would use among the given players, and for each job the players who may do it, best first, with their scores (`turn::squad::set_pieces`). The pick is the first of its order, which the screens list as it comes; changes nothing |
| `assign_jersey_number` | player_id, jersey_number?, career_token | `Game` | Give one of the user's players a shirt number from 1 to 99, or clear it with null. Refused when another player at the club wears it (`be.error.jerseyNumberTaken`) or the number is out of range |
| `set_player_squad_role` | player_id, squad_role, career_token | `Game` | Change a player's squad role. Moving him to the youth academy is refused past the academy's age limit (`be.error.youthAcademyOverage`) and takes him out of the starting eleven |
| `set_player_training_focus` | player_id, focus?, career_token | `Game` | Set one of the user's players' own training focus (`Physical`, `Technical`, `Tactical`, `Defending`, `Attacking`, `Recovery`). Null clears it. Any other value is `be.error.unknownTrainingFocus`, and he keeps the focus he had. A player at another club is `be.error.playerNotFound` |
| `set_training_groups` | groups, career_token | `Game` | Replace the user's club's training groups as sent. More than `MAX_TRAINING_GROUPS` is refused with `be.error.tooManyTrainingGroups`, but a save that already holds more may keep that many |
| `set_team_kit_pattern` | kit_pattern, career_token | `Game` | Change the club's kit pattern (`Solid`, `Stripes`, `Hoops`, `HalfAndHalf`, `Diagonal`). Only in preseason: otherwise `be.error.kitChangesLockedInSeason` |
| `get_squad_fitness` | — | `SquadFitness` or null | The fitness summary of the user's healthy first-team players (average condition and its band, how many are exhausted, and `warning`: `Warning`, `Critical` or null), the one the staff's fitness warnings read. The training screen's advice goes by the same `warning` as the inbox message, on the exact average. Also returns rounded first-team morale (including injured seniors), null for an empty squad. Null for a manager with no club |
| `get_staff` | team_id | `StaffSlice` | A club's staff and the hiring market, each with a rating and tier. Each market row carries the reason the club cannot sign him, if it cannot. Also every scouting and youth scouting assignment |
| `get_club_league_standing` | team_id | The club's league table, position and standing, or null | Any club, not only the manager's; in a split season the half the year is on; cups have no table |
| `get_team_card` | team_id | The club's card from the clubs directory (`slices::teams::query_team_card`), or null for an id no club has | `club_ovr` (the club's Club OVR at full strength, `club_rating`) is null for a club outside the manager's division (`KnowledgeView::knows_squad_at`) and for a club that cannot field eleven, so the team profile, Home and the directory show the same rating or the same "–". `total_value` adds the values the club may see: exact for a squad it knows, else the foot of a range that ends at `total_value_to` |
| `get_team_selection_ratings` | — | Every club's squad, best rated first, with its average by the club card's rule (`slices::team_selection`) | Only before a career begins (no club, no career behind him); an empty list once one has, when the knowledge rule decides what the manager sees |
| `get_scouted_report` | player_id | The scout's dated attribute snapshot with `out_of_date`, or null | Out of date means scouted before the world's yearly work last ran (`Game::last_season_rollover_on`), when every player aged and the season's growth applied; decided in Rust |
| `get_player_knowledge` | player_ids | Per player: `own`, `known` (a club in the manager's division), `scouted` (with `scouted_on` and `current`) or `unknown` (a player the club has not scouted); an id that matches no player is omitted from the answer | The one rule for what the manager's club knows about a player (`ofm_core::player_knowledge`); screens hide what it does not know. The serialized `Game` still carries every value |
| `get_visible_wage` | player_id | `exact` (the club's own player), `approximate` (a scouted player: two significant figures) or `hidden`, each with `weekly` where shown; null for an id no player has | `ofm_core::player_knowledge::visible_wage`; for one player's profile only, never a list |
| `get_potential_opinion` | player_id | The club's opinion of his potential: `low`–`high` (a range that held the true value on the day it was formed: today for the coaches, the report's day for a scout), `band` (the tier of its middle), `certainty` (`confident`, `fairly_sure`, `unsure`, `guess`: the judge's eye, read off the range's width) and `source` (`scout` with `scout_name`, `scouted_on` and `current`: false for a report from before the last season end, shown as an old report; or `coaches`); null when the club holds none | `ofm_core::player_knowledge::potential_opinion`: the coaches' live opinion of a player who has trained with the club for 42 days, otherwise the range a scout wrote into his report (v062). Never the true potential, and never on a list |
| `get_youth_prospect_opinions` | message_id | The reporting scout's opinion of each prospect in a youth scouting report, by prospect id, in `get_potential_opinion`'s shape (always a `scout` source); empty for a report written before reports carried opinions | `ofm_core::player_knowledge::youth_prospect_opinions`: the range the scout gave each prospect when the report was written (`MessageContext.youth_prospect_opinions`), read as a scout report. Signing a prospect hands the same opinion to his scout report |
| `get_youth_prospect_values` | message_id | Each prospect's value by id as `{ from, to }`. The club sees a range until he joins, then his current value with `to` null. An unknown report gives an empty result. | `ofm_core::player_knowledge::youth_prospect_values` applies the usual player value rule. Only the stored report keeps the original price. The copy sent to the screen has zero in its place. |
| `get_youth_prospect_wages` | message_id | The weekly wage of each prospect in a youth scouting report, by prospect id: `{ from, to }`, the range of what he would sign on today, exact (`to` null) while he is the club's own. Empty for an id that names no such report | `ofm_core::player_knowledge::youth_prospect_wages`, for the academy's shortlist |
| `get_player_career` | player_id | His career for the profile: `by_season` (newest first; each item is tagged `kind`: a `season` row of `season`, `club_id`, `club_name`, `appearances`, `goals`, `assists`, `in_progress` and `on_loan`, or a `move` line of `date`, `movement`, `from_club_name`, `to_club_name`, `fee` and `loan_end`, placed where the move happened), `by_club` (the same rows summed per club: first and last season and the sums, the latest stint first among clubs that share their seasons), `totals`, and `earlier_seasons_unrecorded` (he was 18 the season before the first one played when the world was built, `world_history.first_played_season`, and has no row from before it); an archived retiree's is his saved seasons with none in progress; null for an id neither an active player nor a retiree has | `ofm_core::player_career`: the world's statistics season (the rollover division's calendar; the season in progress began on `Game::last_season_rollover_on`) places each row at the ledger visit that began on the day the row's stint did (rows carry `from`, `until` and the season's own start, `season_began_on`, stamped by the rollover); a row from a save older than those days is matched to a visit by club in order (a stint with no appearance has no row, so that one case stays ambiguous: #1402); the season in progress is split by club from the player's stints; a renewal, a loan's return and a move with no date are not lines |
| `get_position_ratings` | player_id | What he is worth at each position he plays: `source` (`live`, or `report` with `scouted_on` and `current`) and `rows` of `position`, `rating`, `familiarity` (`natural`, `can_play`, `out_of_position`), `deployed`, `key_attributes` (`attribute`, `value`) and `weights` (`attribute`, `weight`: what the game weighs at that position, in percent, the same for every player there): natural first, then alternates, then (own player only) the slot he is played in; null for a player the club knows nothing of | `ofm_core::position_ratings::position_ratings`, through the knowledge rule: live attributes for the club's own player and a division rival, the report's for a scouted one. The key attributes are `player_rating::key_attributes`, the list the rating's critical penalty reads. The weights are `player_rating::position_weights`, the table `ovr_from_attributes` is computed from, so the profile shows what the rating is built from. No "fit" verdict (maintainer, 21 Oct) |
| `get_tactics_lineup` | (none) | The side the manager's club will field: `formation`; `eleven`, slot by slot, of `position`, `player_id`, the `role` he plays there (his own if the slot admits it, else `Standard`) and his `familiarity` there; `substitutes`, the bench as the match builds it (every other available player, best first); `reserves`, everyone else at the club. Player details come from `get_squad`. No club is `be.error.noTeamAssigned` | `ofm_core::tactics_lineup::tactics_lineup`, which reads `turn::squad::match_day_selection`, the selection the kick-off uses, so the Tactics screen shows the side that will play |
| `get_familiarity` | (none) | How each of the manager's club's players stands at every position: `players` of `player_id` and `by_position`, a map from the 17 position names to `natural`, `can_play` or `out_of_position`. Only the club's own players; no club is `be.error.noTeamAssigned` | `ofm_core::familiarity_projection::familiarity_projection`, which calls `player_rating::familiarity` for each (player, position): no screen reads it yet: the squad and tactics screens still grade locally, and slices 2-4 of #589 connect them (slice 4 rewrites this row) |
| `get_manager_standing` | (none) | `board` (`very_pleased`, `satisfied`, `concerned`, `under_threat`) `fans` (`adore`, `behind`, `mixed`, `restless`, `unrest`) and `warning` (`none`, `warned`, `final_warning`: the board's warning on record, which lapses once the board is satisfied again, at 50, the same constant as the `satisfied` band), `warning_cause` (`results`, `finances`, `both`: what the board blames now, by the rule its letters use, so it can move while the warning stands) and `demands` (`met` of `total`: in a mandate season the season target alone, as the review judges it, with `wage_budget_kept` apart: the wage bill against the wage budget today, the wages alone, read live all season; on older objectives every row, and `wage_budget_kept` null) and `objectives` (`none`, `demands`, `current_target`, `earlier_target`: what the saved objective rows stand for, so Home shows them as the target only while they are the current one's) for the user's manager | `ofm_core::manager_standing`: the board is under threat at or below `firing`'s warning threshold (25), where the board actually warns; the Manager tab shows these words instead of picking them from the numbers |
| `get_board_expectation` | (none) | `null` when the board has set the user no mandate; otherwise the mandate (`scope` `full_edition` or `matches_left`, `position_target`, `points_floor`, `requested_points`, `games`, `expected_wins`), `progress` (place, clubs, points, played, remaining), `pace` (the off-course guard's own reading: judged, earned, expected, line, `on_course_from`, the fewest points that reach the line and what the verdict is read from, on_course), `basis` (what the mandate kept when it was issued: the Club OVR rank, the squad's and last season's points, the board's ambition by factor, and `season_limit_points`, what holding the request within its matches took off or added, so the parts add up to the request; `null` for a mandate saved before the board kept it, whose forecast may since have been rescored) and `pressure` (the satisfaction moved since the board was last satisfied, by cause, and the `cause` its warning letters name) | `ofm_core::board_view`: one projection for the Home card and the `season_board_expectation` MCP tool, so neither recomputes a board rule |
| `get_job_board_preview` | team_id | `null` when the job cannot be taken today (no such club, one with a manager, the user's own, or one that is no step up for an employed manager and has made no offer still to be answered) or its board would set no mandate; otherwise `expectation`, in the shape of `get_board_expectation` but with a null `basis` for a club whose squad the manager does not know (outside their division, or any club while out of work), and `wage_budget_percent`, asked apart from the target | `ofm_core::board_preview::job_board_preview`: the real appointment on a copy of the game, so what it shows is what the board asks once the offer is accepted or the application succeeds today. Reads only; the job offer in the inbox asks it, and the `jobs_available` and `inbox_get_messages` MCP tools |
| `get_career_start_board_preview` | team_id | The same shape, without the club's place in the table of a league under way; `null` once the career has begun, or when the matches the career missed could still change it: a cup round drawn among them moves a league match, or a club of that league that came short of players signs one at a kick-off | `ofm_core::board_preview::career_start_board_preview`: the steps of `career::begin_career` on a copy of the game, clock and fixtures included, with the missed matches counted as played and the match engine never run. It still copies the world and may rebuild a season's fixtures, so the team-selection screen asks it for the selected club only; the `game_preview_team` MCP tool reads it too |
| `get_managers_page` | status (`all`, `employed`, `unemployed`) | `managers`: every active manager (`id`, `display_name`, `nationality`, `club` `{id, name}` or null, `interim`, `reputation` `{value, band, tone}`, `record` `{matches, trophies}`), by club name then name, those between jobs last; `vacancies`: every club with no manager (`club_id`, `club_name`, `club_reputation`) | `ofm_core::slices::managers::query_managers_page`. The band is `manager_reputation::ReputationBand` (seven words: World class ≥670, Established, Great, Good, Average, Below average, Unknown <250) and its `RatedTone`; managers retired into the archive are not listed. The record is public, so there is no knowledge gate |
| `get_squad` | team_id | Player rows with `match_day_eligible` | Complete club roster with computed match-day eligibility; youth call-ups retain their academy role |
| `set_formation` | formation, career_token | `Game` | Change team formation |
| `set_slot_position` | slot_index, position, career_token | `Game` | Move one slot of the formation to another position of its line (a centre midfielder asked to play as a defensive midfielder): `player_rating::set_slot_position` is the one rule (the slot exists, the position is of its own line, else `be.error.slotOutOfRange` / `slotPositionOtherLine` / `slotPositionUnknown`); only the moved slot's starter's role is judged (an unrelated move touches no other role); a match waiting at kick-off follows when it plays the team's formation, on a best-effort basis (a hand-off it cannot take is logged, not reported). Only the managed club's moves are played: an AI-run club fields its formation's own slots. A change of formation clears the moves (`Team::change_formation`); a saved tactic holds them |
| `set_play_style` | play_style, career_token | `Game` | Change play style without changing the dials. Unknown styles are refused |
| `apply_tactic_preset` | formation, play_style, keep_instructions?, career_token | `Game` | Apply the formation and play style together. Reset the dials to that style's defaults unless `keep_instructions` is set. An invalid formation or style leaves all tactics unchanged |
| `list_custom_tactics` | - | `CustomTactic[]` | The tactics the player saved (career-scoped, in the save) |
| `get_custom_tactic_differences` | id | `TacticDifferences` | Which parts of the manager's tactic (formation, style, instructions, eleven, roles, takers) differ from the saved tactic; the unsaved badge reads it |
| `save_custom_tactic` | tactic, career_token | `CustomTactic[]` | Add a saved tactic, or replace the one with the same id; returns the library |
| `save_current_tactic` | tactic, career_token | `CustomTactic[]` | Save the team's tactic as it stands, whole (#1189: formation, style, every instruction, the eleven slot by slot with their roles, the set-piece takers), under the draft's id and name; returns the library |
| `apply_custom_tactic` | id, career_token | `Game` | Put a saved tactic on the team: its formation and style, and for a tactic that holds them its instructions, eleven, roles and takers. A player who has left gives his slot and his armband back to the team's current choice |
| `rename_custom_tactic` | id, name, career_token | `CustomTactic[]` | Rename a saved tactic, keeping all it holds; returns the library |
| `delete_custom_tactic` | id, career_token | `CustomTactic[]` | Remove a saved tactic; returns what is left. Every write here is refused with `be.error.careerChanged` when `careerToken` (`Game.career_token`, stamped by `install_career`) is not the active career's |
| `legacy_tactics_import_pending` | - | `bool` | Whether the old browser library still has to be copied into this career |
| `mark_legacy_tactics_imported` | career_token | - | Record that it has been copied in; it never is again |
| `get_tactics_blueprint_status` | play_style? | `{ modified }` | Whether the user's phase dials differ from the blueprint their play style implies (`blueprint_for`); feeds the Tactics unsaved-changes badge |
| `set_training` | focus, intensity, career_token | `Game` | Set training focus and intensity together. An unknown name leaves both unchanged |
| `set_training_schedule` | schedule, career_token | `Game` | Set the weekly training schedule. An unknown schedule leaves the current one in place |
| `get_training_focus_attributes` | - | `TrainingFocusAttributes[]` | Which attributes each training focus trains, for outfield players and for goalkeepers; the same table the daily gains use |
| `get_position_groups` | - | `{ position, group }[]` (17 entries) | The group (`Goalkeeper`, `Defender`, `Midfielder`, `Forward`) of every position, from `ofm_core::position_group` over `Position::to_group_position`, the one rule. Needs no game; feeds `PositionBadge`'s tone through `usePositionGroups` |
| `get_rating_tiers` | - | `PlayerTier[]` (100 entries) | The tier (`S` 81+, `A` 77-80, `B` 70-76, `Rest`) of every rating from 0 to 99, from `ofm_core::player_tier`, the one rule. Needs no game, so the package editor reads it too; the frontend colours a rating by looking it up (`useRatingTiers`) |
| `get_morale_bands` | - | `MoraleStatus[]` (101 entries) | Word key, tone and low/high groups by displayed morale from `ofm_core::morale`. Needs no game. |
| `get_condition_bands` | - | `ConditionStatus[]` (101 entries) | The band (fresh 75+, tiring 40-74, exhausted 25-39, critical), its word and its tone for every condition from 0 to 100, from `ofm_core::training`, the one rule. Needs no game; screens colour a condition by looking it up (`useConditionBands`) |
| `get_hall_of_fame_legends` | - | `HallOfFameLegend[]` | The retired players of the world's archive, ranked by league titles, appearances, goals, then name. A title is a season at a club that won its country's top flight (`ofm_core::hall_of_fame`); a record with a blank or unresolvable `competition_id` keeps the old reading, first place |
| `get_hall_of_fame_champions` | - | `PastChampion[]` | Every league title in the world's past, latest season first, then more wins, then club name. A title is first place in tier 0 of the country's ladder (`ofm_core::hall_of_fame`); a record with a blank or unresolvable `competition_id` keeps the old reading, first place |
| `get_retired_player` | player_id | `ReaderPlayer` | A retiree's profile, read from the archive, without his wages |
| `get_free_agent_opening_offer` | player_id | `{ weekly_wage, contract_years, expected_wage: { from, to } }` | The terms the contract form opens on for a free agent, and what he expects from the manager's club as far as it can tell (`free_agent_expected_wage` in `ofm_core::contracts`). With a [current report](GAME_SYSTEMS.md#what-a-current-scout-report-shows) the offer opens at the request for the reported rating (`to` null). A player who has improved may want more. With no report or an out-of-date one, the offer opens at the middle of the range. Years are those a player his age expects. Rejects a player at a club, a retired one, an unknown id, or a manager with no club |
| `hire_staff` | staff_id, career_token | `Game` | Hire an unattached staff member |
| `release_staff` | staff_id, career_token | `Game` | Release a staff member |
| `get_finance_snapshot` | team_id? | snapshot | The snapshot includes staff in `weekly_wage_spend`. The managed club also gets `weekly_player_wages`, its player bill after loan shares. That field is null for other clubs. `previews.sponsor_pitch_refusal` is the error key a sponsor pitch would be refused with now, or null |
| `request_board_support` | career_token | `{ game, result }` | Emergency cash from the board; once per season |
| `reallocate_board_envelopes` | career_token, wage_delta_weekly | `{ game, result }` | Move weekly wage permission against the transfer limit; does not post cash |

### Transfer and Contract Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `toggle_transfer_list` | player_id, career_token | `Game` | Put one of the user's players on the transfer list, or take him off. A listing lowers the fee his club accepts, so only the user's own players can be listed. A player out on loan, or due to go, cannot be listed; taking one off is always allowed (`transfers::toggle_listing`) |
| `toggle_loan_list` | player_id, career_token | `Game` | The same for the loan list |
| `make_transfer_bid` | player_id, fee, career_token | `{decision, suggested_fee, is_terminal, registration_date, feedback, game}` | Bid for another club's player. The owner accepts, counters or rejects, and breaks off talks after enough rounds. An accepted bid completes today in an open window, or is registered for the day the next window opens (`registration_date`); with no next window it is refused. Refused for the user's own player, one on or due to go on loan, a fee the club cannot afford, or talks the owner has broken off |
| `preview_transfer_bid_financial_impact` | player_id, fee | `{projection}` | What a bid would do to the transfer budget, the cash and the wage bill, before and after; changes nothing. For a player the club doesn't know, or whose report is out of date, the wage he would ask and what follows from it are ranges: `incoming_player_weekly_wage`, `projected_weekly_wage_spend` and `projected_wage_budget_usage_pct` are the foot, with the top in the same name plus `_to`. `blocked_by_wage_policy` means the board would refuse any wage in the range, `may_be_blocked_by_wage_policy` only its top |
| `get_bid_negotiation_status` | player_id | `{offer_id, continues_talks, talks_resume_on}` | Whether the next bid for a player continues an open negotiation, and, when the owner has broken talks off, the day it will talk again |
| `respond_to_offer` | player_id, offer_id, accept, career_token | `Game` | Accept or reject a pending offer for one of the user's players. An accepted sale completes now in an open window or is registered for the next one; a rejection can upset a player who wanted the move |
| `counter_offer` | player_id, offer_id, requested_fee, career_token | `{decision, suggested_fee, is_terminal, registration_date, feedback, game}` | Ask a buying club for more than its pending offer. The fee must be higher than the offer (`be.error.transfers.counterOfferMustExceedCurrentOffer`). The buyer agrees, counters or walks away, and never above what its budget allows |
| `get_resumed_transfer_feedback` | player_id, offer_id | `NegotiationFeedback` | What the other club showed when talks over an offer were last left: its mood, tension and patience. An offer with nothing recorded is read from its round. Changes nothing |
| `make_loan_offer` | player_id, end_date, wage_contribution_pct, buy_option_fee?, career_token | `{decision, offer_id, suggested_wage_contribution_pct, suggested_end_date, suggested_buy_option_fee, is_terminal, game}` | Offer to borrow a loan-listed player from another club. The wage share is 0 to 100, a buy option fee may not be 0, and the end date must fall before his contract ends. Refused for an unlisted player, one with a move already agreed, or an owner who has broken talks off |
| `respond_to_loan_offer` | player_id, offer_id, accept, career_token | `Game` | Accept or reject a pending loan offer for one of the user's players. Accepting is refused when the player already has a move agreed, when his departure would take the squad below its floor, or, for a loan starting today, when the borrower cannot pay its share of his wage |
| `counter_loan_offer` | player_id, offer_id, end_date, wage_contribution_pct, buy_option_fee?, career_token | `{decision, offer_id, suggested_wage_contribution_pct, suggested_end_date, suggested_buy_option_fee, is_terminal, game}` | Answer a pending loan offer for one of the user's players with other terms. The borrower accepts, counters or rejects; the same limits on the wage share and buy option apply |
| `exercise_loan_buy_option` | player_id, career_token | `Game` | Buy a player the user's club has on loan, for the fee his loan's buy option names. Only in an open window, and only for a loan that carries an option |
| `propose_renewal` | player_id, weekly_wage, contract_years, career_token | `{outcome, game, suggested_wage, suggested_years, session_status, is_terminal, cooled_off, feedback}` | Offer one of the user's players a new contract. He accepts, counters or rejects; years outside 1 to the maximum are rejected, and a player whose relationship with the manager has broken down refuses. An accepted wage over the board's wage policy is refused with the policy's error |
| `delegate_renewals` | player_ids?, max_wage_increase_pct, max_contract_years, career_token | `{game, report}` | Let the assistant manager negotiate renewals within a wage rise and length limit: the listed players, or with no list every player whose contract has reached a warning stage and is not marked to leave. Needs an assistant manager (`be.error.contracts.noAssistantManagerAssigned`). The report, also sent to the inbox, gives each player's result |
| `preview_renewal_financial_impact` | player_id, weekly_wage | `{projection}` | The wage bill, weekly spend and cash runway before and after a renewal at this wage, and whether the board's policy allows it; changes nothing. It reads the player's contract club, not only the user's |
| `offer_free_agent_contract` | player_id, weekly_wage, contract_years, career_token | the same shape as `propose_renewal` | Offer a free agent a contract. He rejects an insulting wage (never the one the opening offer suggests), one under his minimum, or years outside 1 to the maximum; he accepts his expected wage and years, and counters anything between. An accepted wage over the board's wage policy is refused |
| `preview_free_agent_contract_impact` | player_id, weekly_wage | `{projection}` | `preview_renewal_financial_impact` for a free agent joining the user's club |
| `set_contract_exit_intent` | player_id, reason?, career_token | `{game}` | Mark one of the user's players to leave when his contract runs out: renewal talks close as blocked by the manager, and delegated renewals pass him by. Refused for a player with no contract |
| `clear_contract_exit_intent` | player_id, career_token | `{game}` | Take the mark off, reopening renewal talks the mark had blocked |
| `get_contract_warning_stages` | player_ids | map from player id to stage or null | Each player's contract warning stage on today's date, the one the daily warnings and renewal urgency read; null beyond a year or after it ends. An id no player has is left out |
| `preview_contract_termination` | player_id | `{preview}` | The severance a release would cost, whether the club could still field a matchday squad, and the squad-floor refusal the release would meet, if any. Refused for a player with no contract or one out on loan |
| `terminate_contract_now` | player_id, career_token | `{game, severance_cost, squad_safety}` | Release one of the user's players and pay the severance. Refused when the club could no longer field a matchday squad or would fall below the squad floor |

### Scouting Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `send_scout` | scout_id, player_id, career_token | `Game` | Send one of the club's scouts to report on a player at another club, for 2 to 5 days by the scout's judging ability. Refused for the club's own player, a player already being scouted, or a scout with no free assignment (`be.error.scouting.scoutAssignmentFull`) |
| `start_youth_scouting` | scout_id, region?, objective?, target_position?, career_token | `Game` | Start a youth search. `region` is `Domestic` (default) or `International`, `objective` `Balanced` (default), `HighPotential` or `ReadySoon`, `target_position` a position group or none; other values are refused. A search with the same region, objective and position already running is refused, as is a scout with no free assignment |
| `cancel_youth_scouting` | assignment_id, career_token | `Game` | Stop a youth search |
| `reassign_youth_scouting` | assignment_id, scout_id, career_token | `Game` | Hand a youth search to another scout, who must have a free assignment and not already run it |

### Messages and News Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_messages_page` | query (`{}`) | `Vec<InboxMessage>` | The inbox excludes future mail. Youth reports keep the proposed terms and hide exact ratings, attributes, potential and market value. The card gets ranges from the two youth prospect commands. |
| `get_archived_messages` | before?, limit | `ArchivedMessagesPage` | A page of archived mail, newest first. `before` is the previous page's `next_before`; `limit` is held between 1 and 200 |
| `get_unread_mail` | (none) | `{unread, urgent}` | How many messages in the inbox are unread, and how many of those are urgent (`slices::inbox::unread_mail`): the sidebar's badge and the dashboard's alert. Future-dated mail is left out |
| `mark_message_read` | message_id, career_token | `Vec<InboxMessage>` | Mark one message read; an unknown id changes nothing. These inbox writes return the inbox rather than the game |
| `mark_all_messages_read` | career_token | `Vec<InboxMessage>` | Mark every message read |
| `delete_message` | message_id, career_token | `Vec<InboxMessage>` | Delete one message |
| `delete_messages` | message_ids, career_token | `Vec<InboxMessage>` | Delete several messages |
| `clear_old_messages` | career_token | `Vec<InboxMessage>` | Delete read messages older than 14 days, keeping any with an action still to answer |
| `resolve_message_action` | message_id, action_id, option_id?, career_token | `{game, effect, effect_i18n_key, effect_i18n_params}` | Answer a message's action. During a match, accepting a job offer returns `be.error.liveMatch.inProgress` and leaves the offer open. Declines and other replies still work. With an option, the player, random event, job offer or youth recruitment handler that owns it applies its effect. A message not yet visible or not there, or an unknown action, is `be.error.actionNotFound`; an answered one is `be.error.actionAlreadyResolved`; a choice answered without one of its own options is `be.error.actionOptionRequired` |
| `get_news_feed` | query (`{}`) | `NewsFeed` | The news articles dated today or earlier and the names of the clubs they mention |

### Club and Finance Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `upgrade_facility` | facility (`Training`, `Medical`, `Scouting`), career_token | `Game` | Pay for the next level of a facility. Refused for a club over budget or in Warning or Critical finance health, and for one without the cash for the next level |
| `request_sponsor_pitch` | career_token | `{game, result}` | Ask for a sponsorship offer: a sponsor's offer arrives in the inbox to accept or decline. Refused when the club's finances do not allow one, an offer is already pending, the club already pitched today, or a sponsor deal is still running |
| `request_marketing_campaign` | career_token | `{game, result}` | Run a marketing campaign: posts its cost and its revenue to the club's books at once and sends a report to the inbox. Refused when the club's finances do not allow one, and for 28 days after the last |

### Statistics Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_player_stats_overview` | player_id | `PlayerStatsOverviewDto` | A player's season figures and his percentiles against his peer group. Friendlies are kept out of the totals |
| `get_player_match_history` | player_id, limit? | `Vec<PlayerMatchHistoryEntryDto>` | A player's latest matches, newest first, 5 unless `limit` says otherwise; empty when no stats are loaded |
| `get_team_stats_overview` | team_id | `TeamStatsOverviewDto` or null | A club's figures summed over its recorded matches; null with none. An unknown club is `be.error.teamNotFound` |
| `get_team_match_history` | team_id, limit? | `Vec<TeamMatchHistoryEntryDto>` | A club's latest matches, newest first, 5 unless `limit` says otherwise |

### World Views Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_players_page` | query (search, position filters, age, rating and value bounds, `in_budget`, scope, team, status, sort, page, page size) | `PlayersPage` | One page of the players list with the total and counts by status. Wage, rating and value are shown only as far as the club knows them, and a rating bound treats an unknown rating as failing it. A stranger's value, or that of a player whose report is out of date, is a range (`market_value` to `market_value_to`, `ofm_core::player_knowledge::VisibleValue`), because the exact one tells his rating; the value bounds, `in_budget` and the sort by value read that range |
| `get_teams_directory` | query (`search`) | `TeamsDirectory` | Every club as a card, grouped by region and league, filtered by name or city |
| `get_competitions_view` | query (`{}`) | `CompetitionsView` | Every competition, with the club, national team and scorer names its screens need, `top_scorers` (each competition's ten leading scorers, in the order of `ofm_core::scoring_order`), the World Cup champions, the followed competitions, `user_competition_id` (the competition Tournaments opens on: the session's choice, or the league the club finished in while that league shows its final table, or null when no competition lists the club) and `final_table_competition_ids` (the leagues `get_final_table` has an answer for). Each knockout round has the English `name` it is stored under and its `stage` (`final`, `semifinal`, `quarterfinal`, or `round_of` with a `size`), read from that name by `ofm_core::knockout_stage`; null for a name the game never writes, which the screen shows as it is. Every `Game` sent to the screens has them too |
| `get_final_table` | competition_id | `FinalTableView` or null | A league's final table from the day its season ended until its new one has a result (`ofm_core::end_of_season::final_table_on_show`): the league with last season's number, clubs, table and matches (without reports), the places whose clubs changed division, the names of its scorers, its `top_scorers` and the new season's first day. It is written as `get_competitions_view` writes a competition. Null when the league shows its own table. Tournaments and Schedule ask it. An unknown competition id is `be.error.competitionNotFound` |
| `get_schedule` | query (`competition_id`) | `ScheduleSlice` | One competition's fixtures grouped into past and upcoming matchdays, and the date of the user's next match. An unknown competition id is `be.error.competitionNotFound` |
| `get_match_report` | career_token, competition_id, fixture_id | `NamedMatchReport` or null | One match's statistics and events (`report`), and the names of the players in it who have retired since (`retired_player_names`, by player id): `Game` no longer has them. The game sent to the screens holds the reports of the user's own matches only (`ofm_core::wire`), so the round digest asks for each other match it lists, and Schedule and Tournaments for the match whose score is opened. Null for a match with no report. A match of a finished season is found too, since Tournaments shows one until the new season starts. An unknown competition is `be.error.competitionNotFound`, an unknown match `be.error.liveMatch.fixtureNotFound`, and a replaced career `be.error.careerChanged` |

### Manager Profile Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_manager_profiles` | — | `Vec<ManagerProfile>` | The saved manager identities, most recently used first. Needs no game |
| `save_manager_profile` | first_name, last_name, dob, nationality, force? | `ManagerProfile` | Save an identity. A profile with the same four fields is reused and marked used now, unless `force` asks for a separate copy |
| `update_manager_profile` | id, first_name, last_name, dob, nationality | `ManagerProfile` or null | Change a profile's identity, keeping its id and creation date; null for an unknown id |
| `touch_manager_profile` | id | `bool` | Mark a profile used now; false for an unknown id |
| `delete_manager_profile` | id | `bool` | Remove a profile; false for an unknown id |

### Job Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_available_jobs` | — | `Vec<JobOpportunity>` | Up to 4 clubs without a manager, best reputation first: for a manager out of work, those within his reputation's reach; for one in a job, only clubs that are a step up |
| `apply_for_job` | team_id, career_token | `{result, game}` | Apply for a vacant club's job. An open match gives `be.error.liveMatch.inProgress` without recording an application. Otherwise `result` is `hired`, `rejected`, `invalid_team` (no such club, or it has a manager), `same_team` or `not_better_club`. The chance of being hired falls as the club's reputation rises above the manager's |

### Packages and World Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_nations` | — | `Vec<NationInfo>` | Every nation's code, name and region. Needs no game |
| `list_installed_packages` | — | `Vec<PackageInfo>` | The `.ofm` packages in the app's packages folder, by name, with their counts and logo |
| `install_package` | path | `PackageInfo` | Copy a `.ofm` archive into the packages folder and extract its artwork. Refused before anything is copied for an archive over the size limit, one with no manifest, a package that needs a newer game, an unsafe id, or a validation or cross-reference error (the first error's code) |
| `uninstall_package` | id | — | Delete an installed package's archive and its extracted artwork |
| `check_package_stack` | package_ids | `Vec<ConflictInfo>` | Report [warnings and errors](modding/INSTALLING_PACKAGES.md#multiple-packages-and-merging) from `generator::validate_package_stack` before merging |
| `inspect_world_package` | path | `{name, teamCount, playerCount, issues}` | Check a world package as the world a career would start on, for the new-game picker. With any issue, the folder name stands in for the name and the counts are 0 |
| `validate_world_package` | path | `Vec<PackageIssue>` | The issues `inspect_world_package` would find, without building the world |
| `validate_competition_definitions` | world_source?, definitions_json | `Vec<CompetitionDefinitionIssue>` | Check a competition definition file, JSON or YAML, against a world; empty means valid. A file that does not parse is `be.error.competitionDef.parseFailed` |
| `write_temp_database` | json | `String` | Parse a world from JSON and write it, normalised, to `databases/imported_<timestamp>.json` in the app data folder; returns the path |

### Portrait Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `generate_player_portrait` | request | `PlayerPortraitResponse` | Render a player's generated portrait into the app's portrait cache, or find it there, and return its cache path. The portrait is the same for the same player details |
| `prewarm_player_portraits` | requests | `PrewarmPlayerPortraitsResponse` | Render a batch of portraits into the cache ahead of need. A portrait that fails is counted in `failed_count` and logged, not returned as an error |

### Simulation Lab Commands

The `/sim-lab` page builds synthetic teams to tune the match engine without a loaded game. An invalid play style or formation returns a translation key starting with `be.error.customTactic.`. Other errors are in plain English.

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `run_sim_batch` | config | `SimBatchResults` | Play 1 to 100,000 matches between two synthetic teams of the given ratings, styles and formations, with optional engine probability overrides, and return aggregate statistics including the actual seed as a decimal string. Both sides must have a valid formation, as in a single seeded match. A missing or null seed requests a fresh seed; submit the returned string with the same config to reproduce the match statistics. Legacy numeric seed requests remain accepted |
| `run_single_seeded_match` | seed, home_style, away_style, home_formation, away_formation, home_rating, away_rating | `SingleMatchResult` | Play one seeded match with the default engine settings and return its score, possession, shots, cards, corners and fouls |

### Settings Commands

| Command | Parameters | Returns | Description |
|---------|-----------|---------|-------------|
| `get_settings` | — | `AppSettings` | Load settings from disk |
| `save_settings` | settings | — | Persist settings |
| `clear_all_saves` | None | `ClearSavesReport` | Keep the open career and its copies. Try to delete every other listed career with its copies. Report the open save kept, names that remain, the unread file count and any index update failure |
| `export_world_database` | export_path | `String` | Export world to JSON |
| `collect_diagnostics` | — | `ReportPreview` | The report preview: app version, platform and webview, the logs and their redacted sizes. Packs the logs once and holds that snapshot, named by `snapshot_id`, for the export and the upload to send |
| `export_report_bundle` | snapshot_id, output_path, report_text, include_save | `BundleSummary` | Write the previewed report bundle where the player chose; refuses a snapshot that is no longer held |
| `redact_report_fields` | values | `Vec<String>` | Redact free text for anything leaving outside the bundle |
| `suggested_report_file_name` | — | `String` | Dated default name for the save dialog |
| `report_upload_available` | — | `bool` | Whether OFMHub takes reports right now: reads its `/bug-reports/config` (the kill switch). Debug builds honour `OFM_BUG_REPORT_URL` |
| `upload_report_bundle` | request (`snapshotId`, `reportText`, `fields`, `includeSave`, `consent`, `screenshotPaths`, `packagePaths`) | `UploadReceipt` | With consent, build the previewed bundle privately and send it to OFMHub as multipart ([contract](api/bug-reports.md)); a retry with the same request resends the first build's bytes; records the reference. Rejects with `{kind, key, retry_after_seconds}` |
| `discard_prepared_report` | snapshot_id (optional) | — | The report dialog is gone: remove the held build (which may contain the save) and the snapshot it previewed, if still held. A stale `ofm-upload-*` folder in the cache dir is also swept at startup |
| `list_submitted_reports` | — | `Vec<SubmittedReport>` | Reference codes from `reports.json`, newest first |
| `crash_notice` | — | `Option<CrashNotice>` | When the last session crashed: time, version, and the start of the panic message through the report bundle's redactor (it prefills the report; the prompt shows only time and version). Offered until the player answers the launch prompt |
| `dismiss_crash_notice` | — | — | The launch crash prompt was answered; not offered again this launch |
| `channel_save_copy_offer` | — | `Option<ChannelSaveCopyOffer>` | Once: the other build's saves this build can open, plus those left behind (newer or unreadable), and which build they are in. `None` once answered, when there is nothing to offer, or on a nightly that already has saves (#583) |
| `channel_save_copy_plan` | — | `Option<ChannelSaveCopyOffer>` | Settings: the other build's saves this build can open and those it leaves behind, whatever the first-launch answer was (#1482). `None` on stable until a nightly has run here |
| `copy_other_channel_saves` | — | `SaveCopyReport` | Settings: copy those saves under the import lock; never overwrites, records no answer |
| `careers_played_on_there` | — | `Option<CareersPlayedOnThere>` | Settings: careers here whose save in the other build, by the copy's record, holds everything here and was saved there since; the file there whole (#583, E2-2). `None` when the other build has no saves folder |
| `delete_career_played_on_there` | `save_id` | `DeleteHereOutcome` | Recheck the local career under the save manager and import locks before deleting it. An open career or one no longer behind stays. Return `missing` if its file or entry is already gone |
| `answer_channel_save_copy_offer` | copy | `SaveCopyReport` | Copy those saves into this build's own folder (or decline) and record the answer; never writes to the other build's folder |
| `check_for_update` | — | `Option<UpdateOffer>` | Main menu: this launch's update from this build's own feed, only with online features and auto-check on, no career open, and a build that can be updated. The feed is read once per launch, and the update is offered to every main menu until the player answers it. `None` otherwise, or when the feed has nothing newer for this channel (#583) |
| `install_update` | version | — | Install the update offered (exactly that version), then relaunch. Refused offline, mid-career, or for a deb/rpm or dev build, and asked again before the install and before the restart, so a career opened during the download is never ended |
| `dismiss_update` | — | — | The player answered the update offer without installing ("Later", or closing it): it is not offered again this launch |
| `switch_channel` | — | `SwitchOutcome` | Settings: the other channel's build from its feed, downloaded and checked like an update, then put beside this one (Windows starts its installer, with its own window; macOS unpacks its app next to this one, never over one already there). Never closes or replaces this build. Refused offline and for a build that switches by the download page; any failure offers that page |
| `channel_switch_plan` | — | `ChannelSwitchPlan` | What the Settings channel entry offers this build: the other channel, how this build gets it (its installer on Windows, an app beside this one on macOS, the download page on Linux and wherever it cannot), and that channel's download page. Reads nothing online |

---

## Data Flow

### New Game Flow

```
MainMenu → Create Manager → Choose World → Choose Team → Dashboard
    │              │               │              │
    │         form input     start_new_game   select_team
    │                        command           command
    │                             │              │
    │                        ┌────┴────┐    ┌────┴────┐
    │                        │Generator│    │  Game   │
    │                        │  +JSON  │    │ created │
    │                        └─────────┘    └─────────┘
```

### Daily Turn Flow

```
Dashboard → "Continue" button → advance_time_with_mode
                                        │
                           ┌────────────┼────────────┐
                           │            │            │
                      No match     Live match    Delegate
                           │            │            │
                    process_day()  start_live    simulate
                           │       _match()     instantly
                    ┌──────┴──────┐     │            │
                    │ Training    │  Navigate     apply
                    │ + Recovery  │  to /match    results
                    │ + Messages  │     │            │
                    │ + Clock++   │  [interactive]   │
                    └─────────────┘     │      ┌─────┴─────┐
                                   finish_live  Return to
                                   _match()     Dashboard
                                        │
                                   apply results
                                   + news + clock
```

---

## Frontend Architecture

### Routing

| Route | Component | Description |
|-------|-----------|-------------|
| `/` | `MainMenu` | Main menu with new/load/settings |
| `/team-selection` | `TeamSelection` | Choose club to manage |
| `/dashboard` | `Dashboard` | Main game interface |
| `/match` | `MatchSimulation` | Live match simulation |
| `/settings` | `Settings` | App settings |

### Dashboard Component Architecture

The Dashboard is a slim layout shell (~524 lines) with a sidebar, header, and content area. Content is rendered by tab-specific components:

```
Dashboard.tsx (layout shell)
├── Sidebar: NavItem buttons for each tab
├── Header: Back button, tab title, date, search, finances, Continue
└── Content area (conditional rendering by activeTab):
    ├── HomeTab         — Overview, next match, standings, squad summary
    ├── InboxTab        — Two-pane email client with categories
    ├── ManagerTab      — Manager profile, career stats
    ├── SquadTab        — Player roster table
    ├── TacticsTab      — Formation picker, pitch visualization
    ├── TrainingTab     — Focus/intensity/schedule selection, fitness
    ├── StaffTab        — Staff management (hire/release)
    ├── FinancesTab     — Financial overview
    ├── TransfersTab    — Transfer market with 4 views
    ├── PlayersListTab  — Full player database browser
    ├── TeamsListTab    — All teams grid
    ├── TournamentsTab  — League standings and fixtures
    ├── ScheduleTab     — Calendar of fixtures
    ├── NewsTab         — News feed
    ├── PlayerProfile   — Detailed player view (inline)
    └── TeamProfile     — Detailed team view (inline)
```

**Navigation history**: The Dashboard maintains a `navHistory` stack for back navigation when drilling into player/team profiles from any tab.

### Match Day Components

The match simulation uses a multi-stage orchestrator:

```
MatchSimulation.tsx (orchestrator)
├── PreMatchSetup    — Team sheet, formation, set pieces
├── MatchLive        — Live simulation with events, stats, controls
├── HalfTimeBreak    — Team talk, tactical changes
├── PostMatchScreen  — Result summary, scorers, team talk
└── PressConference  — Post-match press questions
```

Flow: `prematch → first_half → halftime → second_half → postmatch → press`

### Design Language

The UI follows a **"Matchday" broadcast-quality** design language:

- **Colors**: Emerald green primary (#10b981), gold accent (#ffd60a), dark navy backgrounds
- **Typography**: Barlow Condensed (headings, uppercase tracking) + Inter (body)
- **Fonts**: Bundled locally via `@fontsource` packages (no CDN). Inter covers Latin, Latin-ext and Cyrillic; Barlow Condensed has no Cyrillic, so headings fall back to Fira Sans Extra Condensed for Russian, which `src/i18n/fontCoverage.test.ts` pins. Chinese is not bundled: it falls through to the system CJK face.
- **Dark/Light**: Full theme support with system detection

---

## Key Architectural Decisions

### 1. Engine Isolation

The `engine` crate has **no dependency on `domain`**. It defines its own `PlayerData`, `TeamData`, etc. This means:
- The engine can be tested with synthetic data (no need to generate full game worlds)
- Engine types can evolve independently (e.g., adding engine-only fields)
- The `turn.rs` bridge in `ofm_core` handles all type conversion

### 2. `#[serde(default)]` for Backward Compatibility

Use `#[serde(default)]` or a custom default for fields missing from older serialized
data. A new SQLite column also needs a [migration](SAVE_SYSTEM_DESIGN.md#adding-a-migration)
and changes to the repository that reads and writes it.

### 3. Generation Data Lives in Files, Not Rust

Generator definition files (`default_names.json`, `default_nations.json`) live in
`crates/ofm_core/data/` and are resolved through three tiers: the user's
`<app-data>/data/` directory, then the copy bundled beside the installed game,
then the same files compiled in with `include_str!`. This means:
- Users can customize by placing a definition file in their data directory — the
  documented behaviour, which for a long time was documented but not implemented
- The game always works, even from an incomplete install or a dev build with no
  bundled resources
- **There is one copy of the data.** The embedded tier is the *same file* as the
  bundled one, so the compiled-in fallback cannot drift from what ships — which
  is what happened when the fallback was a separate hand-maintained Rust array

Definition files configure *generation*. Hand-authored content — specific clubs,
players, competitions — belongs in `.ofm` packages instead, which merge and
stack. See [DEFINITIONS.md](DEFINITIONS.md).

### 4. Mutex-Based State Management

The backend uses `Mutex<Option<Game>>` rather than `RwLock` or actor patterns. This is simpler and sufficient because:
- Only one game is active at a time
- Commands are sequential from the UI perspective
- Lock contention is negligible (commands are fast)

### 5. `PlayerSnap` Pattern in Engine

The engine uses a "snapshot" pattern (`PlayerSnap`) to work around Rust's borrow checker. Before resolving an action, it clones the relevant player data into a lightweight struct, releasing the immutable borrow on `MatchContext`. This allows event emission (which needs `&mut self`) to happen in the same function.

### 6. Football Identity Codes

The game now distinguishes between general country data and football-facing identity data.
Most countries still use ISO 3166-1 alpha-2 codes (for example, `"ES"`, `"DE"`, `"BR"`), but football-specific identities can use project-owned short codes where the sport diverges from ISO country data, such as `"ENG"`, `"SCO"`, `"WAL"`, and `"NIR"`.

This enables:
- Locale-aware country and football-nation display
- Backward compatibility for legacy demonyms and `GB` saves
- Correct modeling of football nations without forcing a full non-ISO rewrite for the rest of the world

### 7. Frontend Tab Architecture

The Dashboard uses conditional rendering (not routing) for tabs. This means:
- Tab state is preserved when switching between tabs
- No URL changes for tab navigation (clean URLs)
- Profile views (player/team) overlay on top of the current tab with a back-navigation stack

### 8. One Game Window Per App Identifier

A second launch of the same build exits at once, and the running window is restored, shown and
focused (`tauri-plugin-single-instance`, registered first in the builder; `src-tauri/src/single_instance.rs`,
#1486), except in the cases listed below: an MCP launch, a Linux session bus the plugin cannot
use, and the first instant of a launch on Windows and macOS. Two copies of a build share one data
folder. Writers coordinate changes to the [save index](SAVE_SYSTEM_DESIGN.md#3-save-index-save_indexjson)
with `saves/save_index.lock`. That lock covers only the final index update. It does not serialize
gameplay, database writes or settings changes.

What it guarantees, and what it does not:

- **It is keyed on the app identifier**: a D-Bus name on Linux, a named mutex on Windows, a unix
  socket on macOS. Builds with different identifiers do not see each other, so a stable build and a
  nightly build that has its own identifier (#1481) can run side by side, each with its own data
  folder. It does not cover a nightly reading the stable folder: #1481's cross-process lock does.
- **A launch that asks for the MCP server is not guarded** (`--mcp-port`). Agent instances run side
  by side on purpose (`docs/MCP_SERVER.md`, "Multi-Instance Competition Setup"). An MCP launch that
  does not have its own data folder shares it with a GUI instance and nothing stops that; the
  competition setup gives each instance its own.
- **It is left out on Linux when the session address zbus builds is invalid** (`DBUS_SESSION_BUS_ADDRESS`
  set to something that is not a bus address, an empty value say, or no such variable and an
  `XDG_RUNTIME_DIR` that makes an invalid one): the plugin builds the session address with an
  `unwrap` while the app starts, so registering it there would stop the game from starting. A bus that is merely not
  running is not that: the plugin swallows it and the game starts unguarded, as it does in a
  sandboxed package (Flatpak, Snap) that is not allowed to own the name
  `<identifier>.SingleInstance` on the session bus.
- **On Windows a second launch in the first instant of the first can slip through**: the plugin
  creates its mutex a moment before the window it notifies, and a second launch that finds the mutex
  but no window carries on. #1481's cross-process lock is what stays between the two writers then.
- **On macOS two launches started together can both continue**: plugin 2.4.5 binds its unix socket
  in a spawned task, so a second launch that connects before the first has bound it finds no one to
  hand over to and carries on. A second launch started after the first has settled is stopped.
  The same lock is what stays between the two writers then.
- **A launch the guard stops records nothing about graphics.** On Linux the startup attempt
  (`docs/LINUX_GRAPHICS.md`) is written by a plugin registered right after the guard
  (`platform::startup_attempt_plugin`), not by `configure_graphics`: a second launch exits inside
  the guard's setup, never reaches the code that clears the record, and would otherwise count as a
  failed startup and push the next real launch onto CPU compositing.
- A deep link or a file association, if one is added, would arrive through the same second-launch
  callback.

---

## Modding System

OpenFoot Manager supports user-created content through the `.ofm` package format. Packages are ZIP archives containing JSON/YAML entity files and optional image assets.

### Package Loading Pipeline

The game, editor and CLI share the [package validator](../src-tauri/crates/ofm_core/src/generator/package.rs).
For installed packages the game runs these steps.

1. `list_installed_packages` scans the [current build's packages folder](modding/INSTALLING_PACKAGES.md#manual-installation).
   The list is sorted by name. The new game screen sends IDs in selection order.
2. `check_package_stack` reports [conflicts](modding/INSTALLING_PACKAGES.md#multiple-packages-and-merging)
   while the player selects packages. Warnings allow play.
3. `load_world_data_from_package_ids` reads each selected archive with
   `load_world_package_from_ofm`. It checks files and IDs before merging.
4. `merge_world_packages` applies patches last and checks the combined world.
   This lets a patch name a club from its base. The generator builds the career
   from the result. Startup rejects a world without clubs.

### `ofm-cli` Binary Crate

`src-tauri/crates/ofm-cli/` is a standalone binary crate that statically links `ofm_core`. It is **not** part of the Tauri app; it compiles to an independent executable.

```
ofm-cli
  └── ofm_core  (shared library: package loading, validation, export)
```

This means CLI validation results are guaranteed to match in-game validation results — they use the same code.

### Package Editor Tauri Commands

Package authoring commands expose the editor to the React frontend:

| Command | What it does |
|---------|-------------|
| `suggest_package_id` | Given a display name, return its slug or an empty string if no characters survive. Only the CLI's editable file templates substitute a placeholder |
| `preview_participant_count` | Resolve the draft against the project's clubs, countries, confederations and competitions. Return null for a missing or duplicate ID or a selector in a patch without its base. |
| `default_archive_name` | Given the draft package id, return the suggested archive filename for Build. An unusable id falls back to `package.ofm` |
| `create_world_project` | Combine the supplied ID, name, author, description and sample competition selection with the shared new-package defaults. Create `world-editor/<slug>/` under the app data folder and return its path. Refuse unsafe slugs and nonempty folders |
| `extract_ofm_for_editing` | Open a `.ofm` archive as a project in `world-editor/`, returning its folder. Extracts on the first open and keeps the author's edits on later opens |
| `copy_package_asset` | Copy an image into `assets/images/<kind>/<id>.<ext>` of the project, for a `package`, `team`, `player` or `competition`, and return that relative path. Re-picking the file already there leaves it alone |
| `read_file_as_data_url` | A local file as a `data:` URL, so the editor can show images. Refused for a path outside the given base folder |
| `export_teams_csv` | Write the editor's teams to a CSV file for bulk editing. Text cells that start with `=`, `+`, `-` or `@` get a leading apostrophe, so a spreadsheet does not run them as formulas |
| `export_players_csv` | The same for players, with every attribute as a column |
| `create_package_project` | `mkdir` + write `package.json` manifest + empty stub files for each entity type |
| `read_package_project` | `load_world_package(dir)` → return `PackageProjectData` (meta, confederations, countries, teams, players, names, competitions, issues) |
| `get_worlds_library` | Read project counts by path with per-project errors and list installed packages with their counts |
| `validate_package_project` | same loading and refusals as `read_package_project`, returns only `issues` and `warnings` (no entities); the editor's Validate button |
| `save_package_project` | Takes one `SavePackageRequest` (`dir` plus each collection as optional): a collection left out is untouched on disk, one sent empty is written empty. Writes only what was sent (write to temp → rename, as a set) and returns a receipt of the collections written, which the editor marks clean |
| `build_ofm` | Save → validate → `export_directory_to_ofm(dir, output)` |

All entity types (`WorldMetaDef`, `ConfederationDef`, `CountryDef`, `TeamDef`, `PlayerDef`, `NamesDefinition`, `CompetitionDefinition`) are passed directly through Tauri's invoke boundary — they are the same types `ofm_core` uses internally, so no translation layer is needed.

### `.ofm` Archive Format

- Standard ZIP with deflate compression
- Size limits: 256 MB compressed, 1 GB uncompressed, 10,000 files
- Security: paths validated against zip-slip attacks and symlinks
- `read_package_manifest_from_ofm()` finds a `world` manifest in the archive. The package list also reads the definitions for counts.

### Build identity

`src-tauri/src/build_info.rs` names the build a binary came from: the semver, the channel
(`stable`, `nightly`, or `dev` for a build nothing labelled), the short commit and the build date.
They are read at compile time from `OFM_CHANNEL`, `OFM_BUILD_COMMIT` and `OFM_BUILD_DATE`, which
the release workflows set on the tauri-action step; a test reads both workflows as YAML and pins
them. Its display version is `0.3.0-nightly.20261130+abc1234` for a nightly, built as
`prepare-nightly` builds the release's version from the same date and commit, and the bare semver
for a stable release.

Bug-report diagnostics and the crash record carry it (#1487); `X-OFM-Version` sends as much of it
as the hub accepts (`report::hub::version_header`). It is a label: behaviour that differs on a
nightly reads `release_channel::ReleaseChannel`, from the identifier the app runs with (#1481).

### Online features: one gate to the network

The game connects to the internet only when the player turned on "Online features" in Settings,
off by default for everyone (#583, slice B). `application::online::ensure_online` hands out an
`OnlinePermit` only then, and the game's one HTTP client, `report::http::UreqTransport::gated`,
takes one, so code that skips the gate does not compile. The client also re-reads the saved
setting before every request, so an upload already under way stops, unsent, when the player turns
online features off. `src-tauri/tests/online_gate.rs` keeps any
other HTTP client crate out of the shipped manifests and `ureq` out of every module but
`report/http.rs`; `src/onlineGate.test.ts` keeps `fetch`, XHR, sockets and beacons out of the
shipped frontend. A new network feature (the updater) goes through the same gate. Links the player
opens go to their browser and are outside the rule.

### The updater: feeds, versions and signing

`tauri-plugin-updater` is registered (`src-tauri/src/updater.rs`, #583 slice C) with no
permission for the webview, so the frontend cannot start a check; checks run from Rust, in
`updater.rs`, behind the online gate (`online_gate.rs` keeps the crate there).

- **When it checks (slice D).** The main menu calls `check_for_update`, and the feed is read once
  per launch. The rules are in `application/updates.rs`, decided in Rust: online features and the
  automatic check both on (both start off), no career open, and a build that can be updated. A dev
  build or an unbundled binary never checks; on macOS, where the bundler records an unbundled
  binary as `App`, the binary must also run from `<name>.app/Contents/MacOS/`. A missing feed or
  platform is "no update", never an error shown to the player, since no feed exists until the
  first signed release. The update found is kept in the backend (`LaunchUpdate`) until the player
  answers it, so a main menu that went away before the answer arrived loses nothing: the next one
  offers it, built from the settings of that moment.
- **What it offers.** Only a version newer than the running one, from this build's own channel: a
  nightly only a later nightly, a stable build only a release (`may_offer`, set as the plugin's
  comparator). The player sees the version and its notes as plain text, and installs, unless
  auto-install is on. The install takes exactly the update shown, then relaunches. The permit is
  asked again after the download and after the install (`install_then_restart`): a career that
  opened meanwhile (a new game generating, a load, an agent) stops the install, or holds the
  restart until the game is next opened. On Windows the installer closes the game itself, so the
  check after the download is the only gate there. The main menu also holds the offer while a
  career is starting or loading.
- **deb and rpm (D1).** The feed has no package for them, and the package manager owns the
  files, so they are never installed in the app: the player gets a notice and the channel's
  download page, a constant in the code rather than a URL from the unsigned feed.

- **One feed per channel.** `plugins.updater` in `tauri.conf.json` points a stable build at
  `releases/latest/download/latest.json`, the newest stable release. The nightly overlay
  (`tauri.nightly.conf.json`) points a nightly at the fixed `nightly-feed` release, so the two
  channels never offer each other's builds.
- **Versions.** A nightly is built as `<base>-nightly.<run>` (`0.3.0-nightly.412`), the nightly
  workflow's run number, so each run ranks above the one before and below the stable release of
  that base. That version is what the updater compares; the in-app label is still the build
  identity above. A [full retry](../CONTRIBUTING.md#release-workflows) keeps the run number
  and commit. If it starts on a new UTC day, the default tag and display date change while
  the updater version stays the same. Renaming `nightly-tauri-action.yml` restarts the run count,
  and the feed would then refuse every nightly until it passed the old one. Windows nightlies
  build NSIS only because the MSI bundler refuses a pre-release version. Stable releases keep both.
- **After a stable release, bump develop.** A nightly ranks below the stable release of its own
  base, so a base that is not above the newest stable release would make every later nightly
  rank below older code, and offer its players a "switch to stable" that moves them back to it.
  `prepare-nightly` therefore refuses to build until the version in `tauri.conf.json`, the one
  it checks, is above the newest published stable release (#1570). Bump it on develop as soon as
  a release is out, with `src-tauri/Cargo.toml` and `package.json` moved to the same version.
- **Signatures.** `requireSignedVersion` is on: an update must be signed by the committed public
  key *for the version it announces*, so an older signed installer cannot be replayed as a newer
  one. The release workflows decide signing with `.github/scripts/updater-release.mjs prepare`,
  which writes the build's overlay (`src-tauri/tauri.release.conf.json`, never committed): a stable
  release is always signed; a nightly ships unsigned, with a warning, only while the whole keypair
  is missing.
- **The feed.** Each leg uploads its updater file and `.sig`; tauri-action's own `latest.json` is
  off, because its per-leg merge races. `finalize` builds `latest.json` once and attaches it while
  the release is still a draft. It refuses unless every platform has exactly one updater file
  whose `.sig` names the committed key and this version. That is a check of the signatures'
  metadata, not of the files: it does not download the installers. The cryptographic check, that
  the signature matches the bytes, is the installed updater's, before it installs anything. A
  nightly's feed is then copied to `nightly-feed`, only ever forward. The new `latest.json` is
  uploaded beside the old one as `latest.json.<version>`; then the old one is deleted and the
  staged copy renamed into place (a release cannot hold two assets of one name). A failure before
  the delete leaves the old feed serving. A failure between the delete and the rename leaves only
  the staged copy, so installed nightlies find no feed until a re-run of finalize-nightly
  finishes the rename. Either way the highest version, staged or live, is the floor an older
  nightly cannot go below. deb and rpm installs have no entry of their own.

**The signing keypair (maintainer).** Done on 14 Dec 2026: `plugins.updater.pubkey` in
`tauri.conf.json` holds the public key, and the private key is in the `release` environment. The
first-time provisioning steps, kept for the record (they are **not** a key rotation, see below):

1. `npm run tauri -- signer generate -w ~/.tauri/openfootmanager.key` and keep the private key and
   its password somewhere safe. A lost key means installed builds can never update again.
2. Put the private key's contents in the `TAURI_SIGNING_PRIVATE_KEY` secret and its password in
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, both in the `release` environment (or the one the
   `RELEASE_ENVIRONMENT` variable names), the one the build legs
   use.
3. Commit the printed public key as `plugins.updater.pubkey`. From the next nightly on, builds are
   signed and `nightly-feed` is created.

Setting the secret without the public key, or the other way round, fails the build: half a
keypair is always a mistake.

**Rotating the key is a different job.** Every installed build trusts only the public key it was
built with, so it refuses an update signed by a new key (`updater.rs`, the signature check). Nor
can a transition build be signed with the old key under the current pipeline: `updater-release.mjs`
refuses a signature whose key id differs from the committed key. Following the steps above after a
leak would leave every existing install unable to update. Its players would have to reinstall the
first build signed with the new key, by hand, from the download page. A rotation therefore needs
its own plan, such as a transition release signed with the old key that ships the new public key,
which in turn needs the pipeline changed to allow it.
