# Match Simulation

This document describes how OpenFoot Manager simulates football matches. There are two engines. The **live** engine (`live_match/`) plays a match a minute at a time and accepts commands between minutes (substitutions, formation changes, tactical instructions, half-time talks), and depletes condition per minute. The **instant** engine (`engine/`) resolves a whole match in one call and takes no commands.

**Every club fixture in the world is played by the live engine**, whether or not anybody is watching. The difference between the player's own match and the other nine on the same date is who is in the dugout, not which engine plays it: an unwatched match simply has an AI manager on both touchlines. Following a competition decides whether the player sees its fixtures, tables and news, not how it is played. That includes the matches from before the career: when one begins with a season under way (a league that runs on the calendar year, a Brazilian club whose clock goes back to December, a mid-season start), every club match dated before the opening day is played then, the chosen club's by its own manager (`ofm_core::career::begin_career`). A club match that a loaded save still holds for a day that has passed is played as the save loads (`catchup::repair_stranded_fixtures`). National teams have a model of their own.

The instant engine is used only by the tools: `sim-bench` (including its `--phase-sweep` dial table and the control arm of its A/B) and the `sim_lab` developer command. Numbers measured through it describe the same resolution logic but not the same match: no bench, no manager, no per-minute condition.

## Historical Context

The original OFM simulation (documented in `docs/legacy/simulation.rst`) used a detailed event model with 15 pitch zones, transition matrices, and event chains (pass → intercept → foul → free kick). That system tracked possession through a fine-grained state machine.

The current implementation simplifies this to a **5-zone, action-based** model. Rather than modelling individual ball movements across 15 regions with transition matrices, the engine resolves 1–3 **actions per minute** in the current zone, with zone progression driven by action outcomes. This keeps the simulation fast enough for instant mode (a full match in ~2ms) while still producing realistic statistics and event feeds.

---

## Architecture

The simulation lives in the `engine` crate (`src-tauri/crates/engine/`), which is deliberately **decoupled from the domain crate**. It defines its own mirror types (`Position`, `PlayStyle`, `PlayerData`, `TeamData`) so that the engine can be tested and evolved independently.

```
engine/
├── types.rs      # PlayerData, TeamData, MatchConfig, Zone, Side, PlayStyle
├── event.rs      # MatchEvent struct + EventType enum
├── engine/       # Core instant simulation (simulate_with_rng)
├── shared.rs     # Rules and modifiers both engines use
├── rating.rs     # Each player's match rating, from what he did
├── report.rs     # MatchReport, TeamStats, PlayerMatchStats, GoalDetail
├── live_match/   # LiveMatchState for step-by-step simulation
├── ai.rs         # AI manager decision engine
└── lib.rs        # Re-exports
```

The `ofm_core` crate bridges domain ↔ engine:
- `turn/`: converts domain types to engine types, runs simulations, applies results back
- `live_match_manager.rs`: wraps `LiveMatchState` with session management, RNG, AI profiles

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

1. **Possession tick**: the possessing side's counter increments (used for possession % stats).
2. **1–3 actions**: a random number of actions are resolved in the current zone.
3. **Midfield contest**: after actions, a possession contest occurs. The possessing side's midfield rating is compared against the defending side's. If the defender wins, possession flips and the ball resets to midfield, unless a counter-press wins it straight back or the new side breaks straight into its attacking third (see [the dials](#phase-blueprint-tacticsconfig)).

### Action Resolution by Zone

| Current Zone | Resolution Function | Key Players | Outcome on Success | Outcome on Failure |
|---|---|---|---|---|
| Own defense (buildup) | `resolve_buildup` | Defenders pass | Ball → Midfield | Interception, possession flips |
| Midfield | `resolve_midfield` | Midfielder vs Midfielder | Ball → Attacking third | Tackle/Interception, may trigger foul |
| Attacking third | `resolve_attacking_third` | Forward vs Defender | A cross (60% at a normal width) or ball → Attacking box. A cross is decided in the air: a shot at once, or cleared and possession flips | Tackle/Clearance, possible corner (25%), may trigger foul |
| Attacking box | `resolve_shot` | Shooter (any outfield line) vs GK | Goal, ball to midfield | Blocked: ball to midfield. Saved: a corner 40% of the time, with the attack still in the box. Otherwise, and when off target: the other side starts from its own third |

### Shot Resolution

When the ball reaches the attacking box, a shot is taken. This is every shot but a penalty: the finish of a corner or of a free kick near the box goes through here too, so defenders and midfielders can score from those.

The shooter is any outfield player on the pitch, weighted by the line he plays in: 1.0 for a forward, 0.25 for a midfielder, 0.09 for a defender (`SHOT_WEIGHT_*` in `shared.rs`, which gives their source and what they assume). An outfielder who has gone in goal is left out. The striker of a 4-5-1 of equals so scores about 38% of its goals, and `engine/tests/goal_share_tests.rs` pins the shares.

#### Who stands in goal

In a live match nothing goes on while a side has no goalkeeper on the pitch: no minute is played, no interval ends and no shootout begins (`LiveMatchState::needs_a_keeper`). Only a match that the final whistle has decided ends with an empty goal. `step_minute` refuses with `be.error.liveMatch.noKeeper` and changes nothing. A goalkeeper sent off in the middle of a minute ends the play of that minute. If he was sent off for a penalty, the kick waits too (see [In-match penalties](#in-match-penalties)). Somebody then goes in goal before the next one, either a reserve goalkeeper as a substitute or an outfielder from the pitch (`MatchCommand::PutInGoal`):

- The outfielder keeps his own attributes and plays at his goalkeeping familiarity. He takes the goalkeeper's slot, and the gap is in the line he came from.
- A reserve goalkeeper who comes on later takes the goal from him, whoever makes way. The outfielder goes back to the line and slot he left, so the gap is now where the player who made way was. If somebody has already come on in the outfielder's old place, he plays where that player did.
- A reserve goalkeeper who comes on for an outfielder while nobody is in goal takes the goalkeeper's slot as well, and the gap is where the player who made way was.
- Both are still rated as what they were before.
- A reserve goalkeeper who had come on in an outfield line is no stand-in when he goes in goal: nobody takes the goal from him, no place is kept for him, and he is rated as a goalkeeper from then on. Until then he is rated in the line he plays in.
- A computer side brings on its reserve goalkeeper while it has a substitution left, and otherwise puts in the outfielder with the most handling, reflexes and positioning together, the first by id of equals (`LiveMatchState::order_a_stand_in`).
- The goal of the user's own side is his to fill, and the match waits for him (see [Losing a Player](#losing-a-player)). Nobody does it for him, except where nobody can ask: a match he only watches, and one that is played out without him (`LiveMatchSession::run_to_completion`), where the AI does it as for its own side.

The instant engine has no manager to ask, so there another goalkeeper on the pitch stands in goal, or with none the first player still on it, in lineup order.

Both engines count a stand-in's minutes in goal for the clean sheet. On a save, `ShotSaved` keeps the shooter as the primary player and names the stand-in as the secondary player. A regular keeper's saves keep the secondary player empty.

The assister is a midfielder on the pitch other than the shooter, or any other teammate when there is none. A shooter left alone on the pitch has no assist.

1. **Accuracy check** — base accuracy (configurable, default 24.5%) plus `(shooter_rating - 50) / 200`, from the shooter's `shooting + composure + decisions`. Clamped to 15%–85%.
   - **Miss**: 40% chance the shot is blocked, 60% chance off target.
2. **Conversion check** starts at 30% by default. Multiply by the defending side's defensive-line modifier, divide by its short-handed cover in live matches, then add `(shooter_rating - goalkeeper_rating) / 150`. The chance stays between 10% and 70%.
   - **Score**: Goal event emitted with scorer + assister.
   - **Save**: Shot saved event.

The accuracy check uses the Premier League's share of unblocked shots on target, 45.10% over two decades and 49.96% in 2023/24 (premierleague.com, "Season trends: Clinical finishing key to record goals total", 27 May 2024). Conversion is tuned against league goals per match. Across 14 top divisions with generated first keepers in their prime and a 30% base, two pairs of seeds averaged 3.05 and 3.03 in season one, 2.68 and 2.60 in season ten, and 2.76 and 2.73 in season twenty (#1739). `engine/tests/shot_rate_tests.rs` checks both shot rates between equal sides.

### Foul & Discipline

Fouls can occur after tackles in midfield and the attacking third:

1. **Foul probability** — base 40% (`foul_probability`), scaled by the fouler's `aggression` (`0.6 + aggression / 100 × 0.8`), the `HotHead` / `CoolHead` traits and the defending side's pressing and marking. Every shot also carries a fixed 3.6% chance of a foul in the box (`shared::BOX_FOUL_PROBABILITY`). The goalkeeper commits **20%** of those and a defender the rest (see [Goalkeepers and fouls](#goalkeepers-and-fouls)).
2. **If foul occurs in the box** → 50% chance of a **penalty** being awarded (`penalty_probability`).
3. **Card probability** — 20% chance of a card per foul, scaled by aggression (`0.5 + aggression / 100`), and a fifth of that for a player already booked. 2% of cards are a straight red.
4. **Second yellow** → automatic red card and sending off.

The card rates are calibrated against CIES Football Observatory Monthly Report n°57 (Poli, Ravenel and Besson, 2020; cited, not derived): the Big Five show 3.39 to 5.27 yellows and 0.12 to 0.27 reds a match. The shipped world shows about 4.0 and 0.21, with about 19% of matches having a red card. Without the booked player's caution, the real yellow rate would send about twice the real number of players off on a second yellow, since fouls fall on the few players in each duel. `engine/tests/card_rate_tests.rs` pins the rates.
5. **Injury** — 3% chance per foul that somebody is injured, times his own injury risk (his match fitness, `PlayerData::injury_risk`). It may be anyone on the pitch, on either side (see [Who is hurt](#who-is-hurt)). A foul in the box injures nobody.

The card for a foul in the box is shown before the penalty is taken, as on the pitch, so a player sent off for it is already gone. The order changes neither how likely the card is nor how likely the penalty.

Sent-off players are excluded from all future player selection for their team.

### Goalkeepers and fouls

A goalkeeper only fouls in his own box, and his card follows the same rules as anyone's. Penalties and cards stay about as many as they were when only defenders fouled there. He takes a fifth of these fouls from them and adds none, but his own aggression decides his card, so cards move a little where he is calmer or wilder than his defenders.

His 20% share is **assumed**. We found no count of the penalties goalkeepers give away. The nearest is a **sourced** floor: in the Premier League of 2024/25 the five goalkeepers who gave away two or more gave away 12 ([Yahoo Sports](https://sports.yahoo.com/article/premier-league-penalties-won-them-100200926.html)) of the season's 83 (Fantasy Football Scout's count, which we saw quoted but could not open), which is 14% before counting any goalkeeper who gave away one.

With that share about 0.13 fouls a match are a goalkeeper's, and that is **worked out** from the chances above. About 1 goalkeeper is sent off in 1,000 matches (**measured**: 37 in four worlds' seasons of 9,413 matches each). On 20 August 2015 Sky Sports wrote that in the Premier League at least one is sent off every season, and never more than four a season since 2000 ([Martin Tyler's stats](https://www.skysports.com/football/news/12038/9956837/martin-tylers-stats-red-card-records-and-same-scoreline-streaks)). Over 380 matches a season that is 2.6 to 10.5 in 1,000 matches (**sourced**, and up to that date only). The match is below that because it has no rule for denying a clear chance, the usual reason for a goalkeeper's red card. Most of the goalkeepers a side loses here are injured.

### Who is hurt

The match rolls for an injury when play stops for a foul, but most of the injuries in real football are not the fouled player's. So both engines first draw who it might be (`shared::hurt_in_a_foul`), then roll against his own risk. The number of injuries follows from the fouls.

- In **21%** of cases it is the player who was fouled (**sourced**). In the UEFA injury study 21% of match injuries were due to foul play (Ekstrand, Hägglund and Waldén, "Injury incidence and injury patterns in professional football", 2011, [PubMed](https://pubmed.ncbi.nlm.nih.gov/19553225/); the figure is quoted from the full paper, its abstract does not give it).
- Otherwise it is anyone on the pitch, weighted by line: goalkeeper **1.0**, defender **1.91**, midfielder **1.21**, forward **0.93** (**worked out** below).

The weights are set so that the whole comes out as the **sourced** hazard ratios in a UEFA cohort of 26 clubs and 6,140 injuries: against a goalkeeper, 1.91 for a defender, 1.78 for a midfielder and 1.82 for a forward (Kristenson, Waldén, Ekstrand and Hägglund, "Lower injury rates for newcomers to professional soccer", 2013, [PubMed](https://pubmed.ncbi.nlm.nih.gov/23613443/)). Those count training as well as matches; that they hold for matches alone is **assumed**. In a 4-4-2 the ratios give each side 1 + 4 × 1.91 + 4 × 1.78 + 2 × 1.82 = 19.4 parts. The fouled players' 21% is 4.07 of them, and 56% of fouls are on midfielders and 44% on forwards (**measured** over the same four seasons, in which a side averages very nearly this 4-4-2), so 2.29 parts are already the midfielders' and 1.79 the forwards'. That leaves 4.83 parts for four midfielders and 1.85 for two forwards.

| Line | Share of injuries | Injuries a match, of 0.57 |
|---|---|---|
| Goalkeepers | 5% | 0.03 |
| Defenders | 39% | 0.22 |
| Midfielders | 37% | 0.21 |
| Forwards | 19% | 0.11 |

The table is **measured**, as the average of those four seasons, and counts each player in the line he plays in, not the position he is natural in. `season-harness --test measure_injured_off` prints a season's, by natural position.

### Serious injuries

The engine only reports that a player is hurt. How badly is rolled by `ofm_core` the moment it happens (`turn/match_injuries.rs`), on the injury's own seeded stream, and the roll after the match gives the same injury again. An injury of 8 days or more is serious: the live session takes the player off (`LiveMatchState::take_off_injured`) on either side and in every match, watched or not. A lighter one lets him play on.

A player off injured is off the pitch as a player sent off is (`is_on_the_pitch` is the one test), and his minutes end there. Unlike a player sent off, he can be replaced. The snapshot lists the two apart, as `sent_off` and `injured_off`.

#### A player out of position

In a club match a player's match rating carries a factor for the line he plays in, from his familiarity with it (`player_rating::familiarity`, the screens' three words): 1.0 where he is natural, **0.967** where he can play (an alternate, another position in his own line, or a winger at wide midfield on his flank), **0.90** out of position (another line, including a keeper outfield or an outfielder in goal). The live engine applies it at each duel that rates a player through `condition_adjusted_skill`, and to each line's strength (`position_attr_avg`, `line_strength`). Three sites read raw attributes instead, so familiarity does not reach them: the header after a cross (aerial against aerial), in-match penalties, and shootout kicks. Of these only a shootout kick reads condition.

`ofm_core/src/turn/squad/familiarity.rs` sets the factors. The line he kicks off in reads his exact slot, so a right-back at left-back pays from the first minute; every other line reads his best familiarity in it, because the engine moves players only between lines (a substitution, a change of shape). The engine's `PlayerData::line_familiarity` defaults to 1.0 in every line, so a caller that does not set it, and the instant engine's synthetic players (sim-bench, the sim lab), pay nothing. The instant engine's duels ignore it.

The size is calibrated: the largest cost that keeps a shipped-world season's outcomes inside run-to-run noise, and under the AI's own price for the same move (`compatibility_penalty`: 14 points for another line, about twice what 10% of a 70 rating costs). Post-match ratings barely react to it, because the rating counts events (passes, tackles, shots), and a duel lost a little more often moves them little.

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

A duel for the ball in midfield or in the attacking third reads four skills of each player (`PlayerSnap` in `shared.rs`). What they are worth is their mean to the fourth power, and the player with the ball wins with chance `a / (a + d)`. So a difference in skill counts for more than it says: with everything else equal, an 80 beats a 70 in 63% of duels and a 75 beats a 70 in 57%. Both engines share the rule (`shared::duel_strength`). A header after a cross is not such a duel: it compares the two players' `aerial` as it is.

We compared this with the plain mean in eight generated worlds, ten seasons each (#1525). In 14 top leagues, last season's champion finishes 20 points above the league's average over 38 matches, up from 16. In the big five European leagues it is about 31. League matches won by five goals or more are 3.1% of all, up from 2.4%. In the big five it is 2.2%.

In the live engine a player brings his attributes to a duel scaled by his **condition** (0–100, `shared::condition_factor`), his familiarity with his line and his morale (`shared::rating_factor`):

```
strength × (0.6 + 0.4 × condition / 100) × familiarity × morale
```

In a duel the strength is the fourth power above, and elsewhere it is the skill itself. These factors, the traits, the play style and the home ground multiply the strength and are not raised to the fourth power. A tired player (condition 50) plays at 80% of his strength. The morale factor is a few percent either way and never leaves `MORALE_FACTOR_RANGE` (0.9 to 1.1). The instant engine has one condition for the whole side, and only its shots read it.

---

## Composite Team Ratings

`TeamData` computes team-level ratings from player attributes by position:

| Rating | Source Players | Attributes Used | Weighting |
|---|---|---|---|
| **Defense** | Defenders (70%) + GK (30%) | Defenders: defending, tackling, positioning, strength. GK: positioning, decisions, strength, pace | Blended average |
| **Midfield** | Midfielders | passing, vision, decisions, stamina | Position average |
| **Attack** | Forwards (75%) + Midfielders (25%) | Forwards: shooting, dribbling, pace, positioning. Midfielders: shooting, passing, vision | Blended average |
| **Goalkeeper** | Goalkeepers | positioning, decisions, pace, strength | Position average |

Of these a match uses only the midfield rating, in the possession contest. Everything else is decided between individual players.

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

These modifiers multiply a player's skill in the duels of that phase, and the side's midfield rating and press. For example, a Counter team's forwards attack at 118% of their skill, but its midfield plays at 92%. The player who defends a midfield duel gets nothing from his side's play style.

---

## Phase Blueprint (TacticsConfig)

On top of the play style, each team carries a `TacticsConfig` (mapped from the
domain `TacticsPhaseSettings`) of nine dials. Every dial defaults to a neutral
option that multiplies by ×1.0, and the transition dials roll nothing, so a
team on its defaults simulates **byte-identically** to one with no dials.

Most dials have a cost as well as a gain. The numbers are the `tactics_*`
functions in `engine::shared`.

| Dial | Hook | Effect |
|---|---|---|
| build_up | build-up pass success | Short retains, Long is riskier |
| width | cross probability + attacking-third duel against the other side's defensive shape | Wide crosses more and pulls a compact block apart, Narrow runs into it |
| def_line | shot conversion conceded + possession contest (def) + how far a break travels | High wins the ball back more and breaks from closer, but concedes better chances in behind; a low line is the reverse |
| marking | foul probability | Man-to-man fouls more, Mixed a little more |
| pressing | possession contest (def) + build-up press + foul probability + **in-match stamina** | Aggressive wins the ball back more, fouls more and tires faster |
| tempo | midfield progression (att) + possession contest retention (att) | Direct is neutral; Patient holds the ball more and breaks through midfield less |
| defensive_shape | attacking-third defence (def) | Compact concedes fewer chances, Stretched more |
| counter_press | possession flip: losing side may re-win the ball | Long wins the ball back more; when it fails, the other side is likelier to break |
| break_speed | possession flip: winner may counter into the final third | Only Fast breaks; Slow plays as Medium |

The weekly AI tactical review in `ofm_core::ai_tactics` treats at least 2.4
goals conceded per game as leaky and at most 0.8 scored as blunt: the same tail
(about 15% and 19%) of the five-match windows `tactical_adaptation_probe` reads, calibrated when a club
scored about **1.6 goals a game**. The probe's guard test fails when the
scoring rate moves away from that, so a scoring change re-reads the window table
before the cutoffs are trusted.

Both the instant engine (`engine/`) and the live engine (`live_match/`) consume
the dials identically, with one exception: the stamina cost of pressing needs
per-minute condition, so it exists only in the live engine, and so in every
match the game plays. The dials' effects are tabulated by
`cargo run -p sim-bench -- --phase-sweep`, each dial's effect on possession %,
shots and goals against a neutral opponent. Read that table with its path in
mind: the sweep runs through the instant engine, so it prices a dial in a match
with no bench and no pressing cost.
`src-tauri/crates/ofm_core/tests/tactical_identity_probe.rs` is the measurement taken on the path the game actually plays.

---

## Home Advantage

The home team receives a configurable multiplier (default **1.08**, i.e. 8% boost) applied to its players' skill in midfield and attacking-third duels, to its midfield rating and to its press. Build-up passes, headers, shots and penalties do not read it. This models the effect of playing at home: crowd support, familiarity with the pitch, etc.

---

## Player Traits

Traits are computed from a player's attributes alone, whatever his position (see `domain::player::compute_traits()`). The engine uses trait names as strings and applies multiplicative bonuses in 7 contexts:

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
| `goal_conversion_base` | 0.30 | Base chance an on-target shot scores |
| `fatigue_per_minute` | 0.20 | Condition loss per minute (live mode) |
| `foul_probability` | 0.40 | Base chance a tackle results in a foul |
| `yellow_card_probability` | 0.20 | Chance a foul produces a yellow |
| `red_card_probability` | 0.02 | Chance a card is direct red |
| `penalty_probability` | 0.50 | Chance a box foul is a penalty |
| `stoppage_time_max` | 4 | Max stoppage time minutes per half |
| `injury_probability` | 0.03 | Chance of injury per foul, at an injury risk of 1.0 |

---

## Match Report

After simulation, a `MatchReport` is generated from the raw event list:

- **TeamStats**: goals, shots (on/off/blocked), passes (completed/intercepted), tackles, interceptions, fouls, corners, free kicks, penalties, cards, possession ticks
- **PlayerMatchStats**: minutes played, goals, assists, shots, passes, tackles, interceptions, fouls, cards, match rating (1.0 to 10.0, or 0 for a player with fewer than `MIN_RATED_MINUTES` minutes, who is not rated)
- **GoalDetails**: minute, side, scorer, assister, and whether it came from open play, a corner, a free kick or a penalty
- **Possession %**: computed from possession ticks: `home_ticks / (home_ticks + away_ticks) × 100`

---

## Live Match System

The live match system (`live_match/`) wraps the core zone-based resolution into a **step-by-step** simulation with:

### Match Phases

```
PreKickOff → FirstHalf → HalfTime → SecondHalf → FullTime
                                                      ↓ (if drawn + extra time allowed)
                                              ExtraTimeFirstHalf → ExtraTimeHalfTime
                                                      → ExtraTimeSecondHalf → ExtraTimeEnd
                                                                                    ↓ (if still drawn)
                                                                            PenaltyShootout → Finished
```

Any phase of play can also go straight to `Finished`, when the match is abandoned.

### Losing a Player

When a player of the manager's own side goes off seriously injured or is sent off in a live match, the match stops at that minute, at every speed. The session names everyone he lost in the minute's `MinuteResult::incidents`, and `step_many` ends there however many minutes were asked for. Nothing stops for a lighter injury, for the other side, in a match he only watches, or when nothing more is to be played (a decided or an abandoned match).

The match screen then asks him what to do (`IncidentPrompt.tsx`), once for everyone lost in that minute:

| He lost | What he can do |
|---|---|
| An outfielder, injured | Make a substitution, or play on with the players left |
| An outfielder, sent off | Make a substitution, change the shape, or continue |
| His goalkeeper | Bring on a reserve goalkeeper, or put an outfielder in goal. When no reserve goalkeeper can come on, putting an outfielder in goal is the main button, with a substitution second |

The first two can be dismissed, and the match goes on at the speed it had. The last one can't while the goal is empty. When he was sent off for a penalty, the prompt says that whoever goes in goal faces it straight away. An empty goal is read from the snapshot (`home_needs_keeper`, `away_needs_keeper`) and not from the minute's result, so it is there again when the match is reopened. The snapshot also says which side still has a penalty to take (`penalty_to_take`, see [In-match penalties](#in-match-penalties)). The snapshot also lists the bench players a substitution would bring on now (`home_can_come_on`, `away_can_come_on`), so the screen offers nothing the engine refuses. It recommends nobody.

### An abandoned match

A side needs seven players on the pitch (`MIN_PLAYERS_ON_THE_PITCH`, Law 3). Players sent off and players off injured both count against it. When a side has fewer, the match ends in that minute, even if the side still has a substitution left (`LiveMatchState::abandon_for_a_short_side`). It holds for every match of the live engine, watched or not, and for AI agents.

- **The score.** The other side wins 3-0, or keeps its lead if that is more than three goals: 2-2 and 4-1 become 3-0, and 5-1 stays (`awarded_score`). When both sides fall short in the same minute nobody is awarded the win and the score stands.
- **A cup tie** goes to the side awarded the win, with no extra time and no shootout. If both fell short at a level score, the home side goes through, as in a tie neither side could start.
- **A shootout** that has begun goes on: the rule is about play. A side that falls short in the last minute before it never reaches it.
- **The players** keep what they did. Goals, cards, minutes, ratings and clean sheets come from the match as it was played, so the scorers can differ from the score.

The match ends with one `MatchAbandoned` event for each side that fell short. The stored report keeps the event, and `MatchResult::abandonment()` reads from it which side it was and when. The inbox message, the news report and the match screens all use that. The rest of the game sees a played match with the awarded score: the table, form, morale, the fans, the board and the gate money. A level score is stored with no shootout, which `competition_completion` accepts for an abandoned match.

The rule draws no random number, so a match in which nobody falls short plays as it did. The instant engine does not have it; no match of a career is played there.

### Commands

A match that is over (finished, or decided by a final whistle) takes no command: each is refused with `be.error.liveMatch.matchOver`, and nobody on a bench can come on.

Users (and AI) can inject commands between minutes:

- **Substitute** — swap a player on the pitch with a bench player (max 5 subs per match)
- **ChangeFormation** — change the team's formation (e.g. "4-3-3" → "3-5-2"). Players stay in their line while the new shape has room for them; a line with too many passes its best-suited player one line toward the line that is short, so a back five takes its extra defender from midfield and a gap two lines away is filled through the middle. A player off injured whom nobody has replaced goes to the line where the new shape still has a place, so whoever comes on for him plays there. A change to the same shape moves nobody, and the eleven is regrouped back to front so player i keeps slot i.
- **ChangePlayStyle** — switch between the 6 play styles
- **ChangePlayerRole**: give a player on the pitch another role
- **ChangeTacticalDial**: turn one of the nine dials and leave the others alone
- **PreMatchSwap**: swap a starter with a bench player before kick-off, which uses no substitution
- **PutInGoal**: put an outfield player who is on the pitch in goal ([who stands in goal](#who-stands-in-goal)). Refused for a player off the pitch (`be.error.liveMatch.playerNotOnPitch`) and while the side has a goalkeeper on (`be.error.liveMatch.keeperAlreadyOn`)
- **SetFreeKickTaker / SetCornerTaker / SetPenaltyTaker / SetCaptain** — assign set piece roles
- **SetShootoutOrder**: set the order of the kicks ([penalty shootout](#penalty-shootout))

### Stamina Depletion

In live mode, player condition depletes each minute based on `fatigue_per_minute`, the player's stamina and match fitness, his side's pressing and, for a Pressing Forward, his role. A `condition_adjusted_skill()` function scales a player's passes, duels, shots and saves by his current condition, so fatigued players perform worse. Headers after a cross and fouls don't read it. This makes substitutions tactically meaningful.

### In-match penalties

Both engines rate the taker by the average of shooting and composure, the same two attributes that determine the order on the Tactics page. The goalkeeper's rating is the average of positioning and decisions. The chance of scoring is `0.75 + (taker rating - goalkeeper rating) / 300`, with a minimum of 55% and a maximum of 92%. Condition has no effect on this kick.

In a live match, a penalty awarded during play is taken by the side's designated penalty taker while that player is on the pitch. Otherwise, or when the taker has been sent off, gone off injured or been substituted, it goes to a forward. With no forward left it goes to a midfielder, then a defender, and the goalkeeper takes it only when nobody else is left. The instant engine picks a forward or, if none is left, any available player. Both engines leave the stand-in out of the automatic draw while a teammate can take the kick.

The card for the foul comes first. When it sends the goalkeeper off in a live match, the kick waits until somebody is in goal (`LiveMatchState::penalty_to_take`), and the side that is to take it keeps the ball. The next minute is that kick and nothing else, against the reserve goalkeeper or the outfielder who went in. Time is extended for it, as Law 10 has it: a period does not end with a penalty still to be taken. If the red card leaves the side with fewer than seven players, the match is abandoned and the kick is never taken. In the instant engine it is taken at once, against another goalkeeper if the side has one on the pitch, otherwise against the first player still on it.

### Penalty Shootout

The taker's rating is still the average of shooting and composure. In a shootout the goalkeeper's rating is the average of reflexes and handling. The engine multiplies `0.75 + (taker rating - goalkeeper rating) / 300` by the taker's condition divided by 100. This multiplier can range from 0.70 to 1.00. The final chance of scoring has the same 55% minimum and 92% maximum as a penalty in play.

If a match is drawn after extra time (when allowed), a penalty shootout is resolved:
- 5 rounds of alternating penalties, home first. Within them, the shootout ends as soon as one side can no longer catch up, even mid-round: its remaining kicks, all scored, would still leave it behind (the Laws of the Game). The away side can then end one kick short
- If still tied, sudden death rounds continue until one team leads after equal attempts: a sudden-death round is always completed
- Only players still on the pitch at the final whistle can take part. The designated taker goes first. The rest follow in order of penalty skill, highest first, with the goalkeeper last. In sudden death the order continues until everyone has kicked, then starts again
- Both sides use only as many kickers as the side with fewer players on the pitch; the side with more drops the end of its order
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
- **Reputation** (0–1000): his club's. No decision reads it directly: it sets his experience and, with his record, his personality
- **Experience** (0–100, a tenth of the reputation): decides which checkpoints he works to, how early he replaces a spent
  player, and how often he gets a close call wrong
- **Personality**: `Pragmatist` waits for the scheduled moments; `Visionary` reaches for a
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
| One of his own goes off injured and nobody can come on | every manager, that minute |
| A goal, either way | `Reactive` always; `Visionary` when it went against him |
| Nobody left in goal | every manager, every minute, ahead of everything else |

Exhaustion is judged **every** minute rather than at a checkpoint: a spent player is not a
judgement call, and the condition economy is calibrated on that branch firing the minute a
starter crosses the line.

### What he decides

**Substitutions** (one per evaluation, in this order):
1. Nobody in goal, or an outfielder standing in: a bench keeper comes on, for a player off injured
   if there is one and otherwise for the most spent outfielder, forwards first. He goes in goal
   rather than into the vacated slot. With no bench keeper or no substitution left, an outfielder
   goes in goal if nobody is there.
2. A player off injured: the best player on the bench for his line comes on, at once.
3. Any starter below the fatigue threshold (55 − 0.1 × experience from 75', 45 − 0.08 × experience
   from 60', otherwise 35) — replaced in kind.
4. Chasing — two goals down at any checkpoint, one goal down from 60'. A forward comes on for the
   most spent defender or midfielder, never breaking up a back four below three.
5. Protecting a lead from 80' — a defender comes on for the most spent forward, always leaving one
   up front.

Who comes off is whoever has least left to give. Two players within 10 condition points look
identical from the touchline, and a manager takes the wrong one off with probability
(1 − experience/100)/2 — the in-match twin of the lineup picker's misjudgement. It never decides
*whether* he acts.

**Tactical changes** (one per evaluation):
- A `Visionary` who is losing from 60' changes shape first: 4-4-2 → 4-3-3 → 4-2-3-1, and 4-5-1 →
  4-2-3-1. The chain ends, so this fires at most twice.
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

1. **`turn/squad.rs`**: the single domain→engine squad builder, shared by both match
   paths. `build_team_with_bench()` picks eleven slot-aligned starters from the club's fit
   players and returns the bench separately, so only actual participants are handed to the
   engine. Who picks them depends on whose club it is: the user's own club goes through
   `select_starting_xi()`, which honours the saved XI and rebuilds one only when fewer than
   eight saved starters are still available; every other club goes through
   `ai_select_starting_xi()`, a reputation-driven policy that rotates for freshness. A club
   with too few fit players to fill the formation makes the shortfall up from its injured
   list rather than fielding a short side. A club that still cannot field seven
   forfeits 3-0, and the match goes down as 0-0 when neither can (`turn/forfeit.rs`): the engine
   would [abandon](#an-abandoned-match) such a match in its first minute. When it is the player's own
   match, no live session opens and `matchday::finish_forfeited_matchday_with_capture()`
   finishes the day instead. The builder also maps
   positions, play styles, roles, the nine tactical dials, and all 19 attributes + traits.
2. **`simulate_matchday_with_capture()`**: for each fixture on a match day, runs a `LiveMatchSession`
   to completion through `play_unwatched_fixture()`. The bench comes with it, so an
   unwatched match has substitutions and tactical changes like any other; `user_side` is
   cleared, because with nobody watching, both dugouts are the AI's — including the player's
   own club when the day was advanced past its fixture. A knockout tie plays extra time and,
   if still level, the engine's penalty shootout.
3. **`apply_match_report()`**: writes results back to the domain: fixture status, match result, the standings when the match counts for a table, and the player season stats (goals, assists, cards, rating, clean sheets) when it is competitive.
4. **`apply_player_stats()`**: updates individual `PlayerSeasonStats` from the engine's `PlayerMatchStats`.

For live matches, `live_match_manager.rs` provides:
- **`kick_off_live_match()`**: the entry point for a real match: brings both squads up to what a match needs, then builds the session
- **`create_live_match()`**: builds a `LiveMatchSession` from the current game state, using the same `turn/squad.rs` builder and keeping the bench for substitutions. It only reads the game
- **`LiveMatchSession`**: wraps `LiveMatchState` with an RNG, AI profiles for both sides, and metadata. Provides `step()`, `step_many()`, `run_to_completion()`, `snapshot()`, and `apply_command()` methods. Its snapshot also says which position each starter of both sides plays (`home_slot_positions`, `away_slot_positions`): the slot he stands in, moved where his manager moved it. The engine knows only lines, so the session fills these in, and the match screens name positions from them.

---

## Test Coverage

The engine's tests are in `src-tauri/crates/engine/tests/`, and the unit tests of each rule are beside its code. Run them from the repository root:

```bash
cargo test --manifest-path src-tauri/Cargo.toml -p engine
```

| Files | What they cover |
|---|---|
| `simulation_tests.rs` | The instant engine: zones, events, determinism under a seed, balance between strong and weak sides, the report |
| `live_match_tests.rs` | The live engine: phases, extra time, substitutions, commands, stamina, the report |
| `ai_decision_tests.rs` | What the AI manager decides, and when |
| `shootout_tests.rs` | Who takes the kicks, in what order, and when a shootout ends |
| `play_style_tests.rs`, `tactics_phase_tests.rs`, `role_effect_tests.rs` | That play styles, dials and roles move the match the way they say |
| `familiarity_tests.rs`, `morale_tests.rs`, `injury_risk_tests.rs`, `rating_tests.rs` | What a player out of position, his mood and his fitness do, and how he is rated |
| `card_rate_tests.rs`, `goal_share_tests.rs`, `shot_rate_tests.rs`, `short_handed_tests.rs` | Calibration: cards, who scores, shots and a side a man short stay close to real football |
