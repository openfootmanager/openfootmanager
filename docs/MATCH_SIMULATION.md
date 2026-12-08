# Match Simulation

This document describes how OpenFoot Manager simulates football matches. There are two engines. The **live** engine (`live_match/`) plays a match a minute at a time and accepts commands between minutes — substitutions, formation changes, tactical instructions, half-time talks — and depletes condition per minute. The **instant** engine (`engine.rs`) resolves a whole match in one call and takes no commands.

**Every fixture in an actively simulated competition is played by the live engine**, whether or not anybody is watching. The difference between the player's own match and the other nine on the same date is who is in the dugout, not which engine plays it: an unwatched match simply has an AI manager on both touchlines. Competitions outside the player's active scope are a third, much cheaper tier — a scoreline model, not a match engine (`turn/dormant.rs`).

The instant engine is now used only by the tools: `sim-bench` (including its `--phase-sweep` dial table and the control arm of its A/B) and the `sim_lab` developer command. Numbers measured through it describe the same resolution logic but not the same match — no bench, no manager, no per-minute condition.

## Historical Context

The original OFM simulation (documented in `docs/legacy/simulation.rst`) used a detailed event model with 15 pitch zones, transition matrices, and event chains (pass → intercept → foul → free kick). That system tracked possession through a fine-grained state machine.

The current implementation simplifies this to a **5-zone, action-based** model. Rather than modelling individual ball movements across 15 regions with transition matrices, the engine resolves 1–3 **actions per minute** in the current zone, with zone progression driven by action outcomes. This keeps the simulation fast enough for instant mode (a full match in ~2ms) while still producing realistic statistics and event feeds.

---

## Architecture

The simulation lives in the `engine` crate (`src-tauri/crates/engine/`), which is deliberately **decoupled from the domain crate**. It defines its own mirror types (`Position`, `PlayStyle`, `PlayerData`, `TeamData`) so that the engine can be tested and evolved independently.

```
engine/
├── types.rs      — PlayerData, TeamData, MatchConfig, Zone, Side, PlayStyle
├── event.rs      — MatchEvent struct + EventType enum (22 event variants)
├── engine.rs     — Core instant simulation (simulate / simulate_with_rng)
├── report.rs     — MatchReport, TeamStats, PlayerMatchStats, GoalDetail
├── live_match.rs — LiveMatchState for step-by-step simulation
├── ai.rs         — AI manager decision engine
└── lib.rs        — Re-exports
```

The `ofm_core` crate bridges domain ↔ engine:
- `turn.rs` — converts domain types to engine types, runs simulations, applies results back
- `live_match_manager.rs` — wraps `LiveMatchState` with session management, RNG, AI profiles

---

## The Zone Model

The pitch is divided into 5 logical zones, viewed from a neutral perspective:

```
┌──────────┬──────────────┬───────────┬──────────────┬──────────┐
│ HomeBox  │ HomeDefense  │ Midfield  │ AwayDefense  │ AwayBox  │
└──────────┴──────────────┴───────────┴──────────────┴──────────┘
  ← Away attacks this way          Home attacks this way →
```

- **HomeBox / AwayBox** — the penalty areas. When the attacking team reaches the opposing box, a **shot** is resolved.
- **HomeDefense / AwayDefense** — the defensive thirds. Attacking here involves dribbles and tackles against defenders.
- **Midfield** — the contested middle. Possession battles, passes, interceptions happen here.

Zone progression is directional: the ball advances toward the attacking team's target box one zone at a time on successful actions, and retreats on failures.

---

## Minute-by-Minute Flow

Each simulated minute follows this sequence:

1. **Possession tick** — the possessing side's counter increments (used for possession % stats).
2. **1–3 actions** — a random number of actions are resolved in the current zone.
3. **Midfield contest** — after actions, a possession contest occurs. The possessing side's midfield rating is compared against the defending side's. If the defender wins, possession flips and the ball resets to midfield.

### Action Resolution by Zone

| Current Zone | Resolution Function | Key Players | Outcome on Success | Outcome on Failure |
|---|---|---|---|---|
| Own defense (buildup) | `resolve_buildup` | Defenders pass | Ball → Midfield | Interception, possession flips |
| Midfield | `resolve_midfield` | Midfielder vs Midfielder | Ball → Attacking third | Tackle/Interception, may trigger foul |
| Attacking third | `resolve_attacking_third` | Forward vs Defender | Ball → Attacking box | Tackle/Clearance, possible corner (25%), may trigger foul |
| Attacking box | `resolve_shot` | Forward shoots vs GK | Goal or save | Shot off/blocked/saved, ball resets to midfield |

### Shot Resolution

When the ball reaches the attacking box, a shot is taken:

1. **Accuracy check** — base accuracy (configurable, default 24.5%) plus `(shooter_rating - 50) / 200`, from the shooter's `shooting + composure + decisions`. Clamped to 15%–85%.
   - **Miss**: 40% chance the shot is blocked, 60% chance off target.
2. **Conversion check** — base conversion (default 25%, times the defending side's defensive-line modifier and divided by its short-handed cover) plus `(shooter_rating - goalkeeper_rating) / 150`. Clamped to 10%–70%.

Both bases are calibrated (#1132). Between two equal 70-rated sides, 46% of unblocked shots go on target, inside the Premier League's 45.10% over two decades to 49.96% in 2023/24 (premierleague.com, "Season trends: Clinical finishing key to record goals total", 27 May 2024; accuracy excluding blocks). This figure is cited, not derived. No open source gives a league-wide share of shots on target scored, so the conversion base is calibrated instead to the derived goal total: the shipped world's season lands in all five of #1001's scoreline bands (openfootball, CC0), at about 2.9 goals a game. It was set again after #1139's ceiling quantile map put more good players into the world: at 28% a season played 3.1 goals a game, with home clean sheets under their band. `engine/tests/shot_rate_tests.rs` pins both shares.
   - **Score**: Goal event emitted with scorer + assister.
   - **Save**: Shot saved event.

### Foul & Discipline

Fouls can occur after tackles in midfield and the attacking third:

1. **Foul probability** — base 40% (`foul_probability`), scaled by the fouler's `aggression` (`0.6 + aggression / 100 × 0.8`), the `HotHead` / `CoolHead` traits and the defending side's pressing and marking. Every shot also carries a fixed 3.6% chance of a foul in the box.
2. **If foul occurs in the box** → 50% chance of a **penalty** being awarded (`penalty_probability`).
3. **Card probability** — 20% chance of a card per foul, scaled by aggression (`0.5 + aggression / 100`), and a fifth of that for a player already booked. 2% of cards are a straight red.
4. **Second yellow** → automatic red card and sending off.

The card rates are calibrated against CIES Football Observatory Monthly Report n°57 (Poli, Ravenel and Besson, 2020; cited, not derived): the Big Five show 3.39 to 5.27 yellows and 0.12 to 0.27 reds a match. The shipped world shows about 4.0 and 0.21, with about 19% of matches having a red card. Without the booked player's caution, the real yellow rate would send about twice the real number of players off on a second yellow, since fouls fall on the few players in each duel. `engine/tests/card_rate_tests.rs` pins the rates.
5. **Injury** — 3% chance per foul that the fouled player is injured.

Sent-off players are excluded from all future player selection for their team.

#### A player out of position

In a club match a player's match rating carries a factor for the line he plays in, from his familiarity with it (`player_rating::familiarity`, the screens' three words): 1.0 where he is natural, **0.967** where he can play (an alternate, another position in his own line, or a winger at wide midfield on his flank), **0.90** out of position (another line, including a keeper outfield or an outfielder in goal). The live engine applies it at each duel that rates a player through `condition_adjusted_skill`, and to each line's strength (`position_attr_avg`, `line_strength`). Three sites read raw attributes instead, so neither familiarity nor condition reaches them: the header after a cross (aerial against aerial), in-match penalties, and shootout kicks.

`ofm_core/src/turn/squad/familiarity.rs` sets the factors. The line he kicks off in reads his exact slot, so a right-back at left-back pays from the first minute; every other line reads his best familiarity in it, because the engine moves players only between lines (a substitution, a change of shape). The engine's `PlayerData::line_familiarity` defaults to 1.0 in every line, so a caller that does not set it, and the instant engine's synthetic players (sim-bench, the sim lab), play exactly as before. The instant engine's duels ignore it.

The size is calibrated: the largest cost that keeps a shipped-world season's outcomes inside run-to-run noise, and under the AI's own price for the same move (`compatibility_penalty`: 14 points for another line, about twice what 10% of a 70 rating costs). Post-match ratings barely react to it, because the rating counts events (passes, tackles, shots), and a duel lost a little more often moves them little.

#### A player stood somewhere of the manager's own

Each action asks one line for a player (the table above): the buildup a defender, the midfield duel a midfielder on each side, the attacking third a forward against a defender. A side nobody has placed answers as it always did: one of that line's players, each as likely as the next.

The manager of the user's club can stand any outfield slot of his eleven anywhere on the Tactics pitch (`Team::slot_spots`, the `set_slot_spot` command). The slot stays in its line, so its position, familiarity and roles do not change, and neither do the line averages (`position_attr_avg`, `line_strength`). What changes is `PlayerData::line_presence`: the starter's weight when each line is asked for a player. `ofm_core::pitch_spot::line_presence` sets it from the spot's depth, in percent from the team's own goal line:

| Depth | Work the slot does |
|---|---|
| up to 36 | defence alone |
| 36 to 44 | defence and midfield, shared by how far across the gap it stands |
| 44 to 64 | midfield alone |
| 64 to 72 | midfield and attack, shared the same way |
| 72 and over | attack alone |

The three shares always add up to one. The engine reads a weight from any other caller the same way: one that is not a positive finite number counts as none, and one above 1 counts as 1, a whole player's. Each band holds where the screens draw that line's slots, so a slot nudged from its drawn place still plays as an unplaced one. A midfielder stood at 68 answers half as many of the midfield's asks as the midfielder beside him and half as many of the attack's as a forward, and when he answers for the attack he plays that action at his familiarity for the attacking line.

A placement that would take the last player out of a line is refused (`pitch_spot::check_no_line_is_emptied`, for a slot of the saved team and for a starter in a live match, `be.error.slotSpotEmptiesALine`): a lone striker can be stood between the lines, where he still does part of the attack's work, but not wholly in midfield. Without that rule the engine's fallback would hand the emptied line back to him, all of it, on top of his share of the line he was stood in. The fallback itself stays for a line emptied some other way (its last player sent off): a line nobody is present in is still answered by the players whose line it is. A substitute takes over the placement of the slot he takes, a substitute goalkeeper takes none, and a change of shape during a match clears that side's placements.

The match carries its own copy. Each starter's snapshot holds the spot his slot was stood at (`PlayerData::pitch_spot`, which the engine carries for the screens and never reads), so the pre-match and match pitches draw him there. On those screens the manager can stand a starter somewhere else (`place_live_match_player`) or have two starters change places (`MatchCommand::SwapStarters`: each takes the other's slot, with its line and placement, and a role his new line does not admit becomes the standard one). Both change the match in progress only; the saved team's placements are the Tactics screen's. Only depth counts: the engine has no left or right, so `lateral` only draws the slot. AI-run clubs place nobody. `engine/src/shared.rs` (`line_presence_tests`) pins the pick and that an unplaced side's draws are unchanged; `engine/tests/line_presence_tests.rs` pins the rest.

`cargo run --release -p sim-bench -- --placement-sweep` measures the lever: for six placements it plays every live match twice from the same seed, with the home starter placed and with nobody placed, the two squads drawn afresh for each match, the away side run by the AI and the home side left as sent out. The run of 8 December 2026 (20,000 matches an arm, seed 42, both sides rated 70) moved the home win rate by these points:

| Placement | Win-rate points | What moved |
|---|---|---|
| 4-4-2, a striker in midfield (depth 60) | 0.0 | He takes none of the side's shots (from 50%) and 18% of its passes |
| 4-5-1, the striker between the lines (depth 66) | -0.2 | He still takes 99.7% of the shots, and 12% of the passes |
| 4-4-2, a centre-back 15 points weaker, in midfield (depth 50) | 0.0 | He takes 16% of the passes (from 2%); goals against 1.02 to 0.99 |
| 4-4-2, a centre midfielder pushed up (depth 68) | -1.6 | He takes 20% of the shots; goals for 1.19 to 1.12 |
| 4-4-2, a midfielder 15 points better, pushed up (depth 68) | +3.0 | He takes 20% of the shots; goals for 1.21 to 1.31 |
| 4-5-1, the striker wholly in midfield (depth 60), which the game refuses | -0.5 | He still takes 99.6% of the shots, and 15% of the passes |

A line's asks are shared among whoever is present in it, by weight. So a player who is the only one present in a line answers all of its asks whatever share he was given there: the lone striker stood between the lines does the whole attack's work and part of the midfield's. The refusal above stops only the case where his share of his own line is none.

#### A side down to ten

In the live engine a player who has left the pitch (`is_on_the_pitch` is the one test for it) costs his side twice:

- **An empty slot in his line.** The midfield rating and the press divide the line's players on the pitch by the line's slots in the side's current shape, so a line one short plays weaker until a change of shape takes the empty slot away. A substitution can't fill it: a sent-off player can't be replaced, and a substitute takes the line of the player he replaces. A line with nobody off is its plain average, whatever the shape names.
- **Ground to cover when it defends.** Its press, its tackles in midfield and the attacking third, and the conversion chance of shots against it are scaled by a cover factor `1 / (1 + 0.7 × players missing)`. A change of shape doesn't lift it: the side is still a man down. Its attacking is untouched.

`engine/tests/short_handed_tests.rs` calibrates both against the literature on red cards. After a red at minute 30, the side left with eleven scores about twice as often (Ridder, Cramer and Hopstaken 1994: ×1.88; Červený, van Ours and van Tuijl 2018: ×2.2). The side down to ten scores about 0.9 times as often, the Ridder end of the band (Ridder: unchanged; Červený: ×0.53). The instant engine (sim-bench, the sim lab) does not model it.

---

## Player Attributes

The engine uses 19 player attributes, grouped into categories:

**Physical**: pace, stamina, strength, agility
**Technical**: passing, shooting, tackling, dribbling, defending
**Mental**: positioning, vision, decisions, composure, aggression, teamwork, leadership
**Goalkeeper**: handling, reflexes, aerial

### Overall Rating

A player's overall rating (OVR) is the mean of the 11 core outfield attributes (pace, stamina, strength, passing, shooting, tackling, dribbling, defending, positioning, vision, decisions).

### Effective Rating

The effective rating accounts for **condition** (stamina/fitness, 0–100):

```
effective_overall = overall × (condition / 100)
```

A tired player (condition 50) performs at half their potential.

---

## Composite Team Ratings

The engine computes team-level ratings from player attributes by position:

| Rating | Source Players | Attributes Used | Weighting |
|---|---|---|---|
| **Defense** | Defenders (70%) + GK (30%) | defending, tackling, positioning, strength | Position average |
| **Midfield** | Midfielders | passing, vision, decisions, stamina | Position average |
| **Attack** | Forwards (75%) + Midfielders (25%) | shooting, dribbling, pace, positioning | Blended average |
| **Goalkeeper** | Goalkeepers | positioning, decisions, pace, strength | Position average |

---

## Play Styles

Each team has a play style that applies multiplicative modifiers to different phases of play:

| Play Style | Midfield | Attack | Defense | Press |
|---|---|---|---|---|
| **Balanced** | 1.00 | 1.00 | 1.00 | 1.00 |
| **Attacking** | 1.00 | **1.12** | 0.93 | 1.00 |
| **Defensive** | 1.00 | 0.93 | **1.12** | 1.00 |
| **Possession** | **1.15** | 0.97 | 1.00 | 1.00 |
| **Counter** | 0.92 | **1.18** | 1.00 | 1.00 |
| **High Press** | 1.00 | 1.00 | 0.95 | **1.20** |

These modifiers are applied to the relevant team rating during action resolution. For example, a Counter team gets an 18% boost to attack rating but an 8% penalty to midfield control.

---

## Phase Blueprint (TacticsConfig)

On top of the play style, each team carries a `TacticsConfig` (mapped from the
domain `TacticsPhaseSettings`) of nine dials. Every dial defaults to a neutral
option that multiplies by ×1.0 — and the transition dials roll nothing — so a
team on its defaults simulates **byte-identically** to the pre-dial engine.

Each dial has exactly one hook and one direction (no opposing effects stacked on
a single dial). The first five are applied in their per-action zone; the rest add
the possession/transition dimension the zones don't cover, hooked into the
per-minute possession contest.

| Dial | Hook | Effect |
|---|---|---|
| build_up | build-up pass success | Short retains, Long is riskier |
| width | cross probability (attacking third) | Wide crosses more |
| def_line | shot conversion conceded | High concedes better chances in behind |
| marking | foul probability | Man-to-man fouls more |
| pressing | possession contest (def) + build-up press + **in-match stamina** | Aggressive wins the ball back more, tires faster |
| tempo | midfield progression (att) + possession contest retention (att) | Direct shoots more / Patient holds the ball |
| defensive_shape | attacking-third defence (def) | Compact concedes fewer chances |
| counter_press | possession flip: losing side may re-win the ball | Long regains possession more |
| break_speed | possession flip: winner may counter into the final third | Fast turns turnovers into chances |

The weekly AI tactical review in `ofm_core::ai_tactics` treats at least 2.4
goals conceded per game as leaky and at most 0.8 scored as blunt: the same tail
(about 15% and 19%) of the five-match windows `tactical_adaptation_probe` reads, calibrated when a club
scored about **1.6 goals a game** (#1132). The probe's guard test fails when the
scoring rate moves away from that, so a scoring change re-reads the window table
before the cutoffs are trusted.

Both the instant engine (`engine/`) and the live engine (`live_match/`) consume
the dials identically, with one exception: the stamina cost of pressing needs
per-minute condition, so it exists only in the live engine — which, since every
competitive fixture goes through that engine, means it is now charged in every
match the game plays. Magnitudes live in `engine::shared` and are tabulated by
`cargo run -p sim-bench -- --phase-sweep`, each dial's effect on possession %,
shots and goals against a neutral opponent. Read that table with its path in
mind: the sweep runs through the instant engine, so it prices a dial in a match
with no bench and no pressing cost. `tests/tactical_identity_probe.rs` is the
measurement taken on the path the game actually plays.

---

## Home Advantage

The home team receives a configurable multiplier (default **1.08**, i.e. 8% boost) applied to all their ratings during action resolution. This models the effect of playing at home — crowd support, familiarity with the pitch, etc.

---

## Player Traits

Traits are computed from a player's attributes and position (see `domain::player::compute_traits()`). The engine uses trait names as strings and applies multiplicative bonuses in 7 contexts:

| Context | Relevant Traits | Bonus |
|---|---|---|
| **Shooting** | Sharpshooter (+8%), CoolHead (+4%), CompleteForward (+5%) | |
| **Dribbling** | Dribbler (+8%), Speedster (+4%), Agile (+4%) | |
| **Passing** | Playmaker (+8%), Visionary (+5%), SetPieceSpecialist (+3%) | |
| **Tackling** | BallWinner (+8%), Rock (+5%), Tank (+4%) | |
| **Goalkeeping** | SafeHands (+8%), CatReflexes (+6%), AerialDominance (+4%) | |
| **Foul** | HotHead (+25% foul chance), CoolHead (−30% foul chance) | |
| **Midfield** | Engine (+6%), TeamPlayer (+4%), Tireless (+3%) | |

Trait bonuses are multiplicative — a Sharpshooter with CoolHead gets `1.08 × 1.04 = 1.123` (12.3% boost) on shooting actions.

---

## Match Configuration

All probabilities and multipliers are tuneable via `MatchConfig`:

| Parameter | Default | Description |
|---|---|---|
| `home_advantage` | 1.08 | Multiplier for home team ratings |
| `shot_accuracy_base` | 0.245 | Base chance a shot is on target |
| `goal_conversion_base` | 0.25 | Base chance an on-target shot scores |
| `fatigue_per_minute` | 0.20 | Condition loss per minute (live mode) |
| `foul_probability` | 0.40 | Base chance a tackle results in a foul |
| `yellow_card_probability` | 0.20 | Chance a foul produces a yellow |
| `red_card_probability` | 0.02 | Chance a card is direct red |
| `penalty_probability` | 0.50 | Chance a box foul is a penalty |
| `stoppage_time_max` | 4 | Max stoppage time minutes per half |
| `injury_probability` | 0.03 | Chance of injury per foul |

---

## Match Report

After simulation, a `MatchReport` is generated from the raw event list:

- **TeamStats** — goals, shots (on/off/blocked), passes (completed/intercepted), tackles, interceptions, fouls, corners, free kicks, penalties, cards, possession ticks
- **PlayerMatchStats** — minutes played, goals, assists, shots, passes, tackles, interceptions, fouls, cards, match rating (0–10)
- **GoalDetails** — minute, scorer, assister, whether it was a penalty
- **Possession %** — computed from possession ticks: `home_ticks / (home_ticks + away_ticks)`

---

## Live Match System

The live match system (`live_match.rs`) wraps the core zone-based resolution into a **step-by-step** simulation with:

### Match Phases

```
PreKickOff → FirstHalf → HalfTime → SecondHalf → FullTime
                                                      ↓ (if drawn + extra time allowed)
                                              ExtraTimeFirstHalf → ExtraTimeHalfTime
                                                      → ExtraTimeSecondHalf → ExtraTimeEnd
                                                                                    ↓ (if still drawn)
                                                                            PenaltyShootout → Finished
```

### Commands

Users (and AI) can inject commands between minutes:

- **Substitute** — swap a player on the pitch with a bench player (max 5 subs per match)
- **ChangeFormation** — change the team's formation (e.g. "4-3-3" → "3-5-2"). Players stay in their line while the new shape has room for them; a line with too many passes its best-suited player one line toward the line that is short, so a back five takes its extra defender from midfield and a gap two lines away is filled through the middle. A change to the same shape moves nobody, and the eleven is regrouped back to front so player i keeps slot i.
- **ChangePlayStyle** — switch between the 6 play styles
- **SetFreeKickTaker / SetCornerTaker / SetPenaltyTaker / SetCaptain** — assign set piece roles

### Stamina Depletion

In live mode, player condition depletes each minute based on `fatigue_per_minute`. A `condition_adjusted_skill()` function scales all attribute checks by the player's current condition, so fatigued players perform worse. This makes substitutions tactically meaningful.

### In-match penalties

A penalty awarded during play is taken by the side's designated penalty taker while that player is on the pitch. Otherwise, or when the taker has been sent off or substituted off, it goes to a forward. With no forward left it goes to a midfielder, then a defender, and the goalkeeper takes it only when nobody else is left.

### Penalty Shootout

If a match is drawn after extra time (when allowed), a penalty shootout is resolved:
- 5 rounds of alternating penalties, home first. Within them, the shootout ends as soon as one side can no longer catch up, even mid-round: its remaining kicks, all scored, would still leave it behind (the Laws of the Game). The away side can then end one kick short
- If still tied, sudden death rounds continue until one team leads after equal attempts: a sudden-death round is always completed
- Each side kicks in an order fixed at the final whistle: the players on the pitch who were not sent off, with the designated penalty taker first, then the rest by penalty skill (shooting + composure, what the kick uses), and the goalkeeper last. Everyone kicks once before anyone kicks twice: the order carries on through sudden death and wraps to the top only after the last kicker has kicked
- Both sides use only as many kickers as the side with fewer players on the pitch; the side with more drops the end of its order
- A side with nobody left on the pitch does not hold the other side to nobody: the other then kicks in its full order
- No substitutions are allowed from the final whistle of extra time, so the players who kick are the ones on the pitch when it blew
- Before the first kick, a manager may reorder their own side with `MatchCommand::SetShootoutOrder` (every eligible player, reordered; the players past the kicker count sit out). AI managers keep the automatic order. The live session shows a manager only their own side's order (`PenaltyShootoutSnapshot.home_order` / `away_order`); the opponent's stays hidden until each kick is taken

### Match Snapshot

At any point, a `MatchSnapshot` can be taken — a serializable view of the entire match state including scores, teams with current conditions, events, phase, substitution records, and bench players. This is what the frontend renders.

---

## AI Manager

The AI manager (`ai.rs`) controls non-player sides during live matches. It is consulted once a
minute and can issue substitution and tactical commands. It reads the match through
`AiObservation` — a borrowed, side-relative view built by `LiveMatchState::observe()`, not a
`MatchSnapshot`.

### AI Profile

Each AI manager has:
- **Reputation** (0–1000) — higher = more sophisticated decisions
- **Experience** (0–100) — decides which checkpoints he works to, how early he replaces a spent
  player, and how often he gets a close call wrong
- **Personality** — `Pragmatist` waits for the scheduled moments; `Visionary` reaches for a
  different shape before a different label and looks up when a goal goes against him; `Reactive`
  takes stock every time the score changes

### When the manager looks up

Reactions are **not** rolled for each minute. A manager takes stock at fixed moments and
immediately when the match changes under him:

| Moment | Who |
|---|---|
| Half-time, and the interval in extra time | every manager |
| 80' | every manager |
| 70' | experience ≥ 40 |
| 60' | experience ≥ 70 |
| 113' | every manager — the last look before penalties |
| A sending-off, either side | every manager, that minute |
| A goal, either way | `Reactive` always; `Visionary` when it went against him |
| Nobody left in goal | every manager, every minute, ahead of everything else |

Exhaustion is judged **every** minute rather than at a checkpoint: a spent player is not a
judgement call, and the condition economy is calibrated on that branch firing the minute a
starter crosses the line.

### What he decides

**Substitutions** (one per evaluation, in this order):
1. No available goalkeeper on the pitch — a bench keeper comes on for the most spent outfielder,
   forwards first. He keeps `Position::Goalkeeper` rather than inheriting the vacated slot.
2. Any starter below the fatigue threshold (55 − experience×10 from 75', 45 − experience×8 from
   60', otherwise 35) — replaced in kind.
3. Chasing — two goals down at any checkpoint, one goal down from 60'. A forward comes on for the
   most spent defender or midfielder, never breaking up a back four below three.
4. Protecting a lead from 80' — a defender comes on for the most spent forward, always leaving one
   up front.

Who comes off is whoever has least left to give. Two players within 10 condition points look
identical from the touchline, and a manager takes the wrong one off with probability
(1 − experience/100)/2 — the in-match twin of the lineup picker's misjudgement. It never decides
*whether* he acts.

**Tactical changes** (one per evaluation):
- A `Visionary` who is losing after 60' changes shape first: 4-4-2 → 4-3-3 → 4-2-3-1. The chain
  ends, so this fires at most twice.
- Otherwise a target play style: Attacking two goals down, or one goal down from 60' unless already
  HighPress; Defensive with a lead from 80', or pinned in one's own half for 7 of the last 10
  minutes with nothing to chase.
- If the style is already right, one dial underneath it (`ChangeTacticalDial`). Chasing: a higher
  line, then a faster break, then a harder press. Protecting: a lower line, then a compact shape,
  then a passive press — subject to the ration on under-priced dials, at most two per side. The
  rule lives once, in `engine::ai::under_priced_dials` and `MAX_UNDER_PRICED_DIALS`; `ai_tactics`
  applies the same one between matches by asking the engine.

**Nothing here ever issues a command to undo an earlier one.** A position that has stopped calling
for a change produces no target rather than the opposite one, so a side that dropped deep under
pressure stays deep when the pressure lifts. That is the hysteresis.

All five substitutions are available to every branch; `max_subs` is the only limit.

---

## Integration: Domain ↔ Engine

The `ofm_core/turn/` bridge is the only place the conversion is allowed to live —
`engine` never imports `domain`, so every domain type is translated here.

1. **`turn/squad.rs`** — the single domain→engine squad builder, shared by both match
   paths. `build_team_with_bench()` picks eleven slot-aligned starters from the club's fit
   players and returns the bench separately, so only actual participants are handed to the
   engine. Who picks them depends on whose club it is: the user's own club goes through
   `select_starting_xi()`, which honours the saved XI and rebuilds one only when fewer than
   eight saved starters are still available; every other club goes through
   `ai_select_starting_xi()`, a reputation-driven policy that rotates for freshness. A club
   with too few fit players to fill the formation makes the shortfall up from its injured
   list rather than fielding a short side — the engine has no forfeit, and an empty side
   would crash it. The builder also maps positions, play styles, roles, the nine tactical
   dials, and all 19 attributes + traits.
2. **`simulate_matchday()`** — for each fixture on a match day, opens a `LiveMatchSession`
   through `create_live_match()` and runs it to completion. The bench comes with it, so an
   unwatched match has substitutions and tactical changes like any other; `user_side` is
   cleared, because with nobody watching, both dugouts are the AI's — including the player's
   own club when the day was advanced past its fixture. A knockout tie plays extra time and,
   if still level, the engine's penalty shootout.
3. **`apply_match_report()`** — writes results back to the domain: fixture status, match result, standings updates, player season stats (goals, assists, cards, rating, clean sheets).
4. **`apply_player_stats()`** — updates individual `PlayerSeasonStats` from the engine's `PlayerMatchStats`.

For live matches, `live_match_manager.rs` provides:
- **`create_live_match()`** — builds a `LiveMatchSession` from the current game state, using the same `turn/squad.rs` builder and keeping the bench for substitutions
- **`LiveMatchSession`** — wraps `LiveMatchState` with an RNG, AI profiles for both sides, and metadata. Provides `step()`, `step_many()`, `run_to_completion()`, `snapshot()`, and `apply_command()` methods.

---

## Test Coverage

The simulation has **69 dedicated tests**:

**Instant simulation** (`tests/simulation_tests.rs` — 36 tests):
- Types: overall rating, condition effect, position counts, rating scaling
- Zones: attacking box, attacking third, defensive third, zone advancement
- Events: builder pattern, goal detection, chronological ordering
- Simulation: deterministic seeds, varied results, goals match scores, scorer IDs
- Balance: strong team dominance, equal teams evenness, home advantage
- Play styles: possession team has more possession
- Stats: player stats populated, shots consistent, pass accuracy in range
- Edge cases: zero stoppage time, high foul probability, JSON serialization
- Realism: average goals per game in 0.5–8.0 range

**Live match** (`tests/live_match_tests.rs` — 33 tests):
- Lifecycle, phase transitions, halftime/fulltime events
- Extra time triggering, penalty shootout resolution
- Substitution mechanics (replace, max enforced, invalid player, recorded in events)
- Tactical commands (formation, play style, set pieces)
- Stamina depletion over match duration
- AI decisions (no early action, no crash, eventual substitutions)
- Score/goals matching, strong team advantage, realistic goals
- Possession percentages, chronological events, bench management, report generation
