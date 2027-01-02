# Game Systems

This document describes the major gameplay systems in OpenFoot Manager beyond match simulation (which is covered in [MATCH_SIMULATION.md](MATCH_SIMULATION.md)).

---

## Table of Contents

- [Turn Processing](#turn-processing)
- [Training System](#training-system)
- [Morale](#morale)
- [Staff System](#staff-system)
- [Player Traits](#player-traits)
- [League & Schedule](#league--schedule)
- [Inbox Messages](#inbox-messages)
- [News System](#news-system)
- [World Generation](#world-generation)
- [Finances](#finances)
- [Transfers](#transfers)
- [The Squad Floor](#the-squad-floor)
- [Youth Intake](#youth-intake)

---

## Turn Processing

The game advances one day at a time via `process_day()` in `ofm_core/src/turn/mod.rs`. Each day follows this sequence:

```
process_day(game)
├── Set the boards' missing forecasts and mandates, settle the loans due today
├── simulate_the_rest_of_the_world(game)
│   ├── Play today's club matches, then the national teams'
│   └── Start the next edition of a cup that ended, then settle the calendar for tomorrow
├── run_training_ground(game)
│   ├── Train or rest the clubs without a match today, on a plan set for computer clubs
│   ├── check_squad_fitness_warnings(game)
│   └── Computer clubs' tactical reviews
├── process_day_common(game)
│   ├── Contracts, weekly finances and morale, the boards' reviews
│   ├── Player conversations, injury recovery, random events, training injuries, scouting
│   ├── Transfers: registrations due, incoming offers, computer clubs' squad planning
│   ├── The squad floor, staff hiring and the staff market
│   ├── Weekly news digest and pre-match messages
│   ├── Dismissals, appointments and job offers
│   └── Close the countries whose season ended, and the yearly work
├── enter_next_day(game)
│   ├── clock.advance_days(1)
│   └── If the new day is 1 January or 1 July, update every player's market value
└── Settle the new day's loans
```

### Match Day Processing

On match days, `simulate_matchday_with_capture()` runs for every competition with a scheduled fixture today, whether or not the career follows it:

1. Finds the competition's scheduled fixtures for today
2. For each fixture, plays it as an unwatched live-engine session, with an AI manager on both
   touchlines: `live_match_manager::play_unwatched_fixture` kicks off through the squad floor's
   gate, builds both sides with `turn::squad::build_team_with_bench` (an eleven and a bench, fit
   players first), and each manager makes substitutions and tactical changes as the match goes.
   Knockout ties play extra time and, if still level, a penalty shootout. A match in which a side is
   left with fewer than seven players ends at once and is awarded to the other side
   ([an abandoned match](MATCH_SIMULATION.md#an-abandoned-match)). A side that
   cannot field seven players forfeits 3-0 (`turn/forfeit.rs`), and it is logged; when neither side
   can it is 0-0. The
   player's own fixture follows the same rule whether it is played live, watched, delegated or
   simulated with the day: it is forfeited, the day moves on, and one inbox message says which side
   was short and the score. The board does not judge it and the fans do not react.
3. Takes the finished match's `MatchReport`
4. Updates fixture status to `Completed` with the `MatchResult`
5. Updates `StandingEntry` for both teams (points: 3/1/0 for win/draw/loss) when the match counts for a table
6. Calls `apply_player_stats()` to update individual `PlayerSeasonStats`, except after a friendly
7. Generates the match report `NewsArticle` in the competitions the career follows, and the
   `InboxMessage` with the result of the player's own league match

Select a finished score in Schedule, tournament fixtures or a knockout bracket to open that match's events and statistics, even in a league the career does not follow.

### Live Match Integration

When the user chooses to play a match live:

1. `advance_time_with_mode("live")` detects the fixture, simulates the other matches of its competition (`simulate_other_matches_with_capture()`) and returns `action: "live_match"`. `"spectator"` does the same for a match the player only watches
2. The frontend navigates to `/match`, the user plays through the match interactively
3. On completion, `finish_live_match()` is called:
   - Applies the match report to standings and player stats
   - Calls `finish_live_match_day()` to generate the news, play the rest of the day's matches, run training and the rest of the day, and advance the clock

---

## Training System

Each club trains or rests on days when it has no fixture in any competition. Three settings control the club's plan.

### Training Focus

| Focus | Attributes Trained | Notes |
|-------|-------------------|-------|
| **Physical** | pace, stamina, strength, agility | Full gain on all 4 |
| **Technical** | passing; shooting/dribbling (outfield) or handling/reflexes (GK) | Full gain on all 3 |
| **Tactical** | positioning, vision, decisions, composure | Full gain on all 4 |
| **Defending** | tackling/defending (outfield) or handling/reflexes (GK), plus strength/positioning (half gain) | Mixed defensive |
| **Attacking** | shooting, dribbling + pace (half gain) | Mixed offensive |
| **Recovery** | None | No condition cost |

### Training Intensity

| Intensity | Gain Multiplier | Condition Cost |
|-----------|----------------|----------------|
| **Low** | 0.5× | 3 points |
| **Medium** | 1.0× | 6 points |
| **High** | 1.5× | 10 points |

### Fresh reserves

At every club, a healthy player **outside the likely eleven** with **more than
85% condition** trains at High on a scheduled training day if the club has set
Medium or High and has fewer than two fixtures in the next seven days. That
includes the day before a single match. Compared with Medium, High gives 50%
more chance of an attribute gain and costs four more condition points before
recovery. **Low** keeps sessions light for everyone.

For your club the likely eleven is the side that would start today, including
saved slots and the usual replacements for unavailable players. Computer clubs
use the first choices in their formation before rotating tired players. The
planner uses that same eleven's average condition to set the team's intensity.

Only the session intensity changes. Individual focus still takes priority over
group focus, then the team default. A player doing Recovery pays no condition
cost and gains no attributes, even at High.

### Training Schedule

| Schedule | Training Days | Rest Days | Days/Week |
|----------|-------------|-----------|-----------|
| **Intense** | Mon–Sat | Sun | 6 |
| **Balanced** | Mon, Tue, Thu, Fri | Wed, Sat, Sun | 4 |
| **Light** | Tue, Thu | Mon, Wed, Fri, Sat, Sun | 2 |

Rest days provide generous condition recovery (10 base, boosted by physio) with no training cost and no attribute gains.

### Attribute Gain Formula

Each training session, for each relevant attribute:

```
gain = 0.15 × intensity_mult × age_factor × coaching_mult × specialization_mult
```

The gain is **probabilistic**: a gain of 0.3 means a 30% chance of +1 to that attribute. Attributes are capped at 99.

### Age Factor

`development::training_factor` uses the player's age on his development curve,
adjusted for position and when he peaks. The age multiplier falls smoothly
from 1.5 at 21 to 1.0 at 26, 0.3 at 30 and zero at 34. The training share
(0.25) and the room left to grow also scale the chance of a gain.

### Condition & Recovery

- **Training days**: condition depleted by cost, then partially recovered (base 3, boosted by physio)
- **Rest days**: no cost, the most recovery of any day (base 10, boosted by physio)
- **Recovery focus**: no cost, highest recovery on a training day (base 9, boosted by physio)
- **Injured players**: receive 50% of base recovery, skip training

Recovery is further modified by each player's stamina attribute:
```
recovery = base × (0.5 + stamina/100 × 0.5)
```

It is then scaled by his age, morale, condition and match fitness (the `recovery_factor_from_*`
functions in `training.rs`): young, happy and fit players recover faster, a spent one more slowly.
An injured player's half skips stamina and condition. Each level of the club's medical facility
above the first adds 10%.

### The near-match taper

Within two days of a fixture in any competition, the likely eleven and anyone
else outside the fresh reserve rule train one step lighter. High becomes Medium.
Medium and Low become recovery work.

A club facing two or more fixtures inside the coming week goes further: every
session is recovery work, whatever its standing intensity. One step down from High
is Medium, which still costs more than it restores, and a club that trained
through a two-match week reached the second match with its squad below 80.

The club's stored focus, intensity and schedule are **not** rewritten: the plan on
the Training tab stays the manager's, and the taper is applied on top of it, per
day. It applies to every club, the player's included.

### The fatigue guard

Below `FATIGUE_GUARD_CONDITION` (40) an individual player is rested regardless of
the team's plan. Team intensity is one setting for a whole squad but the condition
cost is per player, so without this an individually exhausted player in an
otherwise-healthy squad keeps net-losing condition and never climbs out.

This applies to every club too. It is the difference between a squad that
stabilises and one that reaches condition 2 within two months of the season starting.

### Fitness Warnings

After training each day, `check_squad_fitness_warnings()` evaluates the user's squad:

- **Critical** (3+ players below 25% condition: `CRITICAL_PLAYERS_FOR_ALARM`, `CRITICAL_BELOW`): Urgent priority message from Physio/Assistant Manager with schedule-specific advice
- **Warning** (average < 50%, `TIRED_SQUAD_BELOW`, or 4+ players below 40%: `EXHAUSTED_PLAYERS_FOR_WARNING`, `EXHAUSTED_BELOW`): High priority message

Messages are deduplicated per day via `fitness_warn_{date}` IDs. The sender is the team's Physio if one is hired, otherwise the Assistant Manager.

---

## Morale

Morale runs from 0 to 100, and 50 is neutral. The rules for a change are in `ofm_core/src/morale.rs`. Bad news stops at 10, and only a knock from the transfer market can take a player lower.

**A result is judged against what was expected.** A league match uses the expected points frozen at kick-off (`MatchResult.expected_points`). A cup tie or a friendly has none, so both sides are rated when its result is applied. Each point a side was expected to take more than its opponent moves the result's effect by 1.5, down for the favourite and up for the outsider. The result of a win always lifts by at least 1 and that of a defeat always costs at least 1, before the player's own performance and the limits of morale count. A shootout has a winner and a loser too. A heavy defeat costs 3 more for each goal beyond the first.

**A streak counts once,** on the third league win or the third league defeat in a row. Later results of the same streak add nothing.

**Morale fades.** Every Monday, the players of a club that played a competitive match in the last seven days go a tenth of the way back to 50. A club without a match takes that step only on the first Monday of a month, so a squad keeps most of what it built up over the summer. Time doesn't lift a player with an unresolved issue: the manager has to deal with it.

---

## Staff System

Each team can employ staff in 4 roles:

| Role | Training Effect | Notes |
|------|----------------|-------|
| **Assistant Manager** | Coaching quality | Counts as coaching staff for training calculations |
| **Coach** | Coaching quality + specialization bonus | Primary training contributor |
| **Scout** | None | Reports on a player or searches for youngsters, one assignment at a time (`MAX_ASSIGNMENTS_PER_SCOUT`) |
| **Physio** | Recovery multiplier | Boosts condition recovery for all training |

### Staff Attributes

| Attribute | Range | Effect |
|-----------|-------|--------|
| `coaching` | 0–100 | Training quality multiplier: 0→0.85×, 100→1.35× |
| `judging_ability` | 0–100 | A scout's player report: how long it takes (5 days down to 2), how far its attributes may be off, and how many it shows |
| `judging_potential` | 0–100 | How wide the potential range is in a report and in the staff's view of your own players, and how long a youth search takes |
| `physiotherapy` | 0–100 | Recovery bonus: 0→1.0×, 100→1.4× |

### Coaching Bonuses

Computed per team before each training session:

- **No coaching staff**: 0.8× penalty (worse than having any coach)
- **Coaching multiplier**: `0.85 + (avg_coaching / 100) × 0.5` → range 0.85–1.35×
- **Specialization bonus**: 1.25× if the specialization of any coach or assistant manager matches the team's training focus (a training group's own focus does not count)
- **Physio recovery**: `1.0 + (avg_physiotherapy / 100) × 0.4` → range 1.0–1.4×

### Coaching Specializations

| Specialization | Boosts Focus |
|----------------|-------------|
| Fitness | Physical |
| Technique | Technical |
| Tactics | Tactical |
| Defending | Defending |
| Attacking | Attacking |
| GoalKeeping | None: it has no effect |
| Youth | None: it has no effect |

### Hiring & Releasing

- **Hire**: Assigns an unattached staff member to the user's team when the projected weekly wage bill stays within 110% of `wage_budget` and the candidate is within the club's reach: the best staff sign only for the bigger clubs (`staff_signing::signing_refusal`). The hire posts no cash; Monday payday deducts `StaffWages`.
- **Release**: Removes the staff member from the team (becomes unattached again). Does not reverse a cash post.

Generated club staff and the unattached market receive a closed weekly wage from role, club reputation, and the role's rated attribute. The world generates 4 staff per team (AssistantManager, Coach, Scout, Physio) and a market of unattached staff: for each role, one for every four clubs and at least three (`generator/staff_market.rs`). A tenth of the market changes every 30 days.

---

## Player Traits

`compute_traits()` works out a player's traits from attributes alone, whatever the position. It runs when a `Player` is created and again when the attributes change.

What each of the 20 traits asks is one table, `TRAIT_REQUIREMENTS` in `domain/src/player/traits.rs`. The tooltips of the badges read the same table through `src/store/generated/GameRules.ts`. A 21st, Wonderkid, goes by age and potential (`ofm_core::player_rating::qualifies_for_wonderkid`).

### Trait Effects in Simulation

Traits provide multiplicative bonuses during match simulation. See [MATCH_SIMULATION.md — Player Traits](MATCH_SIMULATION.md#player-traits) for the full bonus table.

### Trait Display

On the frontend, traits are rendered as colored badges (`TraitBadge.tsx`) with:
- Lucide icons specific to each trait
- A color and a category for each trait (`TRAIT_META`): physical, technical, mental, goalkeeper or special
- Tooltips with descriptions
- Squad tab shows max 2 badges + overflow count

---

## League & Schedule

### Schedule Generation

Each pair of clubs meets once per leg. A package sets the number of legs with
`format.legs`, which defaults to two. The circle method in `schedule.rs` keeps one
club fixed and rotates the others. With an even number of clubs, one leg takes
`n - 1` rounds. With an odd number it takes `n` rounds, with one club resting each
round. A second leg reverses the venues.

Newly generated divisions in Argentina and Colombia play one leg per half.
The Apertura runs from 1 February to 30 June and the Clausura from 1 July to
31 January of the following year. With 20 clubs each half has 19 rounds and
190 fixtures. Each club hosts nine or ten matches per half. The Clausura reverses
the venues, giving each club 19 home matches in 38 league games.

Rounds normally start a week apart. If the Apertura needs more room for a large
division or a June World Cup, the draw shortens the gap between rounds. The
calendar then moves games to avoid cup ties and international dates. The two halves close together after the last domestic match, including any final (see [The season's end](#the-seasons-end)).

The calendar stores the meeting count in `league_legs`. Completion and renewal
read it through `schedule::league_table_legs`. Board forecasts and targets use
the resulting fixtures. Loading a career keeps the existing schedule and table.
If a save lacks a calendar, the game infers one leg only when the league fixture
count matches one full leg. Otherwise it assumes two. Older halves with two
meetings keep two on renewal and can still overlap.

### Seasons From Before the Career

A new world is given a past of up to 24 seasons, twelve by default (`ofm_core::history`). It is made as the world is built, before a club is chosen, so what a club's board would ask can already be shown.

- **The last three seasons are played.** Each is a copy of the world set back to 1 July of its year, whose league, domestic cup and continental matches the match engine plays, in the competitions the world has. The squads are those of today, and nobody trains, tires, gets hurt, ages or changes club between matches. A player who was under 16 on that 1 July stays out unless his club has no eleven, or no goalkeeper, without him, and one under 18 only fills in for a club short of adults.
- **What they leave** is what a season of a career leaves: a row for each club and each player who appeared, each league's awards, and a rivalry between its top two. The reports go with the copy, so a past match cannot be opened, and cup winners are not kept.
- **Older seasons have a table, a champion and a rivalry for each league.** They have no player rows and no awards, because nobody played them.
- **Managers** get their clubs' rows on their record when a career begins.
- **What an author wrote is left alone**: a league season one of its clubs has a record of, the career of a player who came with one, a rivalry, a season's awards.
- A career that starts in Brazil opens in December and one in Argentina in January, in the middle of Europe's season. The past season that is then still being played is dropped, so European leagues keep two played seasons.
- The world is the same with a past and without one, apart from these records and what boards ask of a club that has won titles.
- The profile of a player who was 18 before the first played season, and has no row from then, says that his earlier seasons are not recorded (`world_history.first_played_season`).

The past of a save never changes: one from before this keeps the seasons it was generated with.

### The Day a Career Opens

A world is built for 1 July of its year, or 1 June in a World Cup year. A club whose league opens earlier in the year sets the clock back to 30 days before its first league match, and a Brazilian club to 15 December. Each competition's calendar is then drawn again for that day (`world::rebuild_competitions_for_management_date`):

- **A career that opens before the date its world was built on finds a country in last year's season while one of its leagues, or of those it exchanges clubs with, has more than 30 days of it to run, and every other competition in this year's** (`world/season_under_way.rs`). An Argentine career for 2033 opens on 2 January, in the middle of England's season of 2032. The days left are counted to the league's last weekly round, before any match is moved.
- Countries exchange clubs when a league of one promotes or relegates into a league of the other. They share a season, because each waits for the other to finish before it renews.
- A cup or a second division is in its country's season if it opens up to 90 days before the league, but not before May. A cup from January to April is in the next year, in the middle of that season. A cup of no country is in the season of its clubs.
- A country with a league that opens within 30 days is in its pre-season, even if last year's rounds would run into it or it exchanges clubs with a country that is still playing.
- A season that is over by then stays over. Its league waits for the next one and keeps its three played seasons, where a league still being played keeps two.
- Only leagues played as a plain table count. A country whose one league is played in groups with a knockout waits for this year's season. Such a league is renewed only at the end of the manager's own season, so one that finished in spring would stand still until then.
- The World Cup and its qualifying keep their dates.
- A Brazilian career opens in December of the year before. Leagues that open from January to March are about to start their new season, and the others are in the one that began that year.

A season that is played again replaces what an author wrote of it: the clubs' records and the awards. A player's authored career stays whole.

A world that already holds results keeps its own date and calendar.

### Matches From Before the Career

A world is built with every competition's calendar and no result, so a season that began before the opening day (a league that runs on the calendar year, Europe's in a South American start, a mid-season start) has matches to play. They are played as the career begins (`ofm_core::career::begin_career`), before the player takes the club:

- Every club match dated before the opening day is played by the match engine, in every competition, followed or not. The chosen club plays its own under its own manager.
- The clubs in those competitions train, tire and get hurt between their matches. Training gives no attribute points, so every player opens at the rating he was built with. Money, contracts, the market, the boards, the inbox and the news wait for the career.
- Calendar clashes are settled from the first missed day, and no match that moves is marked as postponed.
- Forecasts and board mandates are issued again afterwards. A competition already over gets none, and a manager who takes a club in mid-season answers only for the matches left.

A world exported from a career already holds results, and its players are as of the day it was exported. It opens on that day, and only the matches it left unplayed are played: nobody trains, recovers, tires or gets hurt a second time.

National-team matches are not part of it.

### Matches a Save Missed

A save can hold matches for days that have passed: older versions skipped some days, and a career begun in mid-season before 0.4.0 never played the matches from before it. Loading the save plays them (`ofm_core::catchup::repair_stranded_fixtures`), the oldest day first and each with the dice of its own day:

- A club match is played by the match engine between the squads as they are now. It counts for the table, the bracket, the statistics, and the board of a manager who was in charge when that day's matches were due. A round that a cup then draws for a day that has passed is played too, before the matches of any later day.
- Playing it changes nothing else. Nobody ends up more tired, hurt or upset, no club signs a player for it, and no message is sent, no news written and no money moved while it is played.
- What a completed match brings later still comes. The next Monday pays the home club its gate, if the match falls on or after the day the save pays gates from (`gate_settled_from`). A cup round drawn for a day still to come can clash with another match: one of the two is postponed, and the player gets the usual message when it is their club's.
- National-team matches are played afterwards by their own model, with the tiredness and the news they always bring.
- A match that already has a score keeps it, also when an older version gave it one with no match behind it.

The results and their statistics are written to the save at once, so the next load has nothing to play.

### When the season ends

The manager follows the current club or, while out of work, the last club managed.
Taking a new job changes the calendar at once. The club must finish its full league
schedule, including both halves of a split season. The match count covers those tables.

If the current club plays in no league, the first domestic league in the competition
list that has league matches sets the season, whether or not it has started. The same
rule applies if a manager has never had a club or the last club has no usable league.
It stays the same league from year to year, so leagues abroad that end at another time
of the year never end the season a second time. Empty schedules, friendlies, World Cup
qualifying and unplayed fixtures from past dates cannot hold it open.
In a world with only cups there is no league season to advance.

Even at zero matches left, the season waits for other divisions in the same country
as the league that sets the calendar, one that has yet to kick off included. Only divisions
that still have matches to play today or later can delay the end. A league that exchanges clubs with a division abroad also waits for that country.
That lets promotion and relegation happen together.

When the season ends, **Continue** is disabled and Home offers **Start Next Season**.
With no followed division, the manager can still advance but sees no league table,
awards or preview on Home. Starting the season leaves the date and the job offer
timer unchanged. Each renewed league keeps its planned opening date or starts four
weeks from today if that date would be earlier.

### Standings

`StandingEntry` tracks per team:
- Played, Won, Drawn, Lost
- Goals For, Goals Against (the goal difference is worked out from them)
- Points (3 for win, 1 for draw, 0 for loss)

Standings are sorted by: Points → Goal Difference → Goals For.

### Fixture Lifecycle

```
Scheduled → Completed
```

A fixture stays `Scheduled` while its match is played live, and a postponed one stays `Scheduled` with its `postponement` recorded. `FixtureStatus` also has an `InProgress`, which the game never sets.

Each completed fixture stores a `MatchResult`: the goals and scorers, the shootout score if there was one, and the match report. A match that was never played stores why instead of a report.

---

## Inbox Messages

The inbox system provides contextual communication from in-game characters. Message *text* is built by `ofm_core/messages.rs` and its siblings; the generators that decide when to send live across the game modules (`turn/`, `player_events/`, `random_events/`, `finances.rs`, `end_of_season/`, `world_cup.rs`, and more). Which of them send through `ofm_core/inbox.rs` is under [The sent-ledger](#the-sent-ledger).

### Message Categories

| Category | Sender | Trigger |
|----------|--------|---------|
| Welcome | Nobody | Not sent: the welcome to a new club is a BoardDirective |
| LeagueInfo | League Office / International Liaison / Asst. Manager | Season results, World Cup, call-ups, postponed matches |
| MatchPreview | Asst. Manager | Three days before a league fixture |
| MatchResult | Match Reporter / Asst. Manager | After each league match, and after a forfeit or an abandoned match in any competition |
| Training | Physio / Asst. Manager | Fitness warnings, staff advice, reports on loaned players |
| BoardDirective | Chairman | Board objectives, warnings, dismissal, and hiring welcome messages |
| JobOffer | Board of Directors | Vacancy-driven approaches and application replies for unemployed managers |
| Finance | Board / Financial Director / Commercial Director | Budgets, financial warnings, prize money, sponsor offers |
| Transfer | Transfer Committee / Director of Football | Offers, replies to your bids, completed moves, loans |
| Injury | Head Physio | After a club match that injures one of your players (`be.msg.matchInjury.*`) or a training injury: the injury and the expected time out |
| Contract | Asst. Manager / the player | Expiring contracts, renewals, releases, free agents signed |
| ScoutReport | Scout / Asst. Manager | Scouting and youth reports, the youth intake |
| PlayerMorale | The player / Asst. Manager | Player conversations, the weekly mood of the dressing room |
| Media | Press Officer / Community Manager | Press and supporter stories |
| System | Asst. Manager / Director of Football / Community Manager | Save notices, a player's last academy season, community events |

### Message Structure

Each `InboxMessage` has:
- **Subject, body, sender, sender_role, date**
- **Category** and **Priority** (Low, Normal, High, Urgent)
- **Actions**: Interactive buttons (Acknowledge, NavigateTo, ChooseOption, Dismiss)
- **Context**: References to teams, players, fixtures, match results
- **Optional i18n metadata**: backend subject/body/sender keys plus interpolation params for localized rendering

### Message Variations

Some messages have more than one wording, drawn on a seeded stream so that a replayed day reads the same. A match preview has two for a home match and two for an away one.

### The sent-ledger

A message about a condition the game checks again and again goes into the inbox through
`ofm_core/inbox.rs`: `emit`, `emit_once` or `emit_all`. A message that answers something that happens
once, such as a signing, a sacking or a scout's report, may be pushed to `game.messages` directly.

The reason is that **the inbox is not a record of what has been sent.** It is the player's mailbox:
they read it, delete from it, bulk-delete from it, and clear it. Scanning it for a message id
answers "is this still in the inbox" rather than "did we already send this", so a generator that
did so would send a deleted message again the next day.

`Game::emitted_events` is the ledger instead. It is a set of keys, it is persisted with the save, it
is never pruned, and nothing outside `inbox.rs` writes to it. A key is also the message id, so the
two can never disagree.

**Choosing a key chooses how often the event may recur.** A key naming only an entity —
`morale_talk_{player_id}` — means once per save, ever. If the event is a condition that can come
back, the key needs the scope it recurs on:

| Event | Key | Recurs |
|---|---|---|
| World Cup champion | `world_cup_champion_{year}` | once per tournament |
| Promotion / relegation | `promotion_{season}` | once per season |
| Player morale talk | `morale_talk_{player}_{season}` | once per player per season |
| Last academy season | `last_academy_season_{player}_after_{season}` | once per player per yearly run |
| Contract concern | `contract_concern_{player}_{contract_end}_{stage}` | once per contract stage |
| Fitness warning | `fitness_warn_{date}` | once per day |

A message may not be dated later than the game clock. Anything the player has yet to reach is not in
their inbox: `slices::inbox::message_is_visible` hides such a message and keeps it out of the unread
badge, mirroring the same rule for news, and a test in `turn_tests.rs` fails if a generator stamps
one.

A side effect that belongs to a message — the morale hit a contract warning carries — must be gated
on the `bool` these functions return, never on the message's presence in the inbox.

---

## News System

The news system generates public-facing articles about league events, displayed in the News tab. Articles are built by `ofm_core/news.rs` and the modules under `news/`; `turn/news.rs` decides most of when.

### News Categories

| Category | Trigger | Content |
|----------|---------|---------|
| **MatchReport** | After each match played in a followed competition. A forfeited one has no report and appears only in the roundup | Score, scorers, commentary variations |
| **LeagueRoundup** | After each matchday of a followed competition | Summary of all results |
| **StandingsUpdate** | After each matchday of a followed competition | Current league positions |
| **TransferRumour** | Weekly digest (Monday), and a major transfer or loan when it is completed | Gossip/speculation about notable AI players, and announcements of completed moves |
| **TransferRoundup** | Weekly digest (Monday) | The week's completed transfers |
| **InjuryNews** | When a notable player (among his club's three most valuable) at the user's club or in the user's division suffers a training injury | Injury duration and impact report |
| **ManagerialChange** | Manager firing or vacancy fill | Public dismissal and appointment coverage |
| **SeasonPreview** | End of season / preseason rollover | Preseason analysis and contenders |
| **Editorial** | Weekly storylines, season awards, weekly digest, the World Cup | Opinion pieces, standings narratives, World Cup news |

### Article Structure

Each `NewsArticle` has:
- **Headline, body, source, date, category**
- **Team/player IDs**: Referenced entities for linking
- **Match score**: Optional score context for match reports
- **Read status**: Tracks whether the user has read it
- **Optional i18n metadata**: headline/body/source keys plus interpolation params for localized rendering

### Article Generation

Match reports use randomized commentary templates (3 variations per article in a league). They include:
- Result description (win/loss/draw phrasing)
- Scorer details with minutes

League roundup articles summarize all matchday results with scores, standings update articles report the current top positions, managerial-change articles cover firings and appointments, and season preview articles frame the new campaign before kickoff.

**Transfer rumours** are generated every Monday (alongside the weekly digest). Up to 2 notable AI-team players — those with a market value ≥ €800K, an expiring contract (≤ 12 months), or low morale — are picked and receive a speculative gossip article attributed to tabloid-leaning sources (Transfer Intelligence, Sports Gazette, or The Football Herald). These rumours do not correspond to actual pending transfer offers; they are flavour-driven speculation.

### Match injuries

The match engine records an injury event when a player is hurt on the pitch. `turn/match_injuries.rs` turns each one into a real injury on that player when the result is applied: one injury per player, never on someone already injured, and never one the engine did not produce. The injury comes from `player_wear::roll_injury`, shared with national-team friendlies: a severity band by weight, then a name and a number of days within it. The weights are the UEFA Elite Club Injury Study's injuries per team per season by days of absence (19 slight under 3 days, 15 minor 3-7, 14 moderate 8-28, 7 major over 28, out of 55). The roll is seeded from the day, the fixture and the player. An injury to a player of the user's club sends one physio message through the sent-ledger, keyed by fixture and player, so a deleted message is never resent. The same roll is asked during the match, when the player is hurt: 8 days or more and he leaves the pitch ([serious injuries](MATCH_SIMULATION.md#serious-injuries)).

### Training injuries

`training/injuries.rs` rolls them for every club, once a day, after the day's matches and the day's recovery. A club with a fixture that day, in any competition, did not train. At each other club one player not already injured is picked, and his fitness scales a 2% chance that the session hurts him (`player_wear::injury_multiplier_from_fitness`). The injury comes from `player_wear::roll_training_injury`: the slight, minor and moderate bands of the match roll, so a knee bruise lasts what it lasts after a match. Each club rolls on its own seeded stream (seed, date and club), so another club's squad never changes what happens at this one. Only an injury at the user's club sends an inbox message, through the sent-ledger.

**Injury news** articles are generated when a notable player suffers a training-ground injury at a club the user follows: the club he follows (`end_of_season::followed_club`: his own, or the last one he managed when out of work) or one in that club's league (`end_of_season::user_division`). A manager who has never had a club follows none, so he gets no training-injury news. A player is notable when he is among his club's three most valuable players (`training/injuries.rs::is_notable`). A notable player hurt anywhere else is injured silently (`training/injuries.rs::injury_makes_the_news`). The article reports the injury duration and is attributed to a factual source (League Wire, The Football Herald, or Match Day Press).

---

## World Generation

World generation creates the teams, players and staff a career starts from; its competitions and their schedules are made when the career starts. See [DEFINITIONS.md](DEFINITIONS.md) for the file format.

### Generation Flow

```
generate_world(sources)
├── Load the names and nations definitions
├── Generate the clubs of each nation, division by division
├── For each club:
│   ├── Create Team with randomized reputation and finances
│   ├── Generate 22 players (2 GK, 7 DEF, 7 MID, 6 FWD) and an academy goalkeeper
│   │   └── For each player:
│   │       ├── Pick nationality (60% team country, 40% random)
│   │       ├── Pick name from nationality pool
│   │       ├── Generate attributes by position
│   │       ├── Compute traits
│   │       └── Set contract, wage, market value
│   └── Generate 4 staff (AssistantManager, Coach, Scout, Physio)
├── Generate four free agents for each club, one per position group
├── Fill the staff market
└── Return the teams, players and staff
```

### Player Generation

A generated first goalkeeper turns 26 to 30 in the opening year and comes from a pool centred three rating points above his club’s usual level. The second keeper is still a youngster, and a package that names a keeper keeps him in the first slot.

- **Nationalities**: 60% weighted toward team country, 40% from any pool
- **Names**: Picked from nationality-specific pools (first + last names)
- **Attributes**: Randomized by position with different ranges:
  - GK: high handling/reflexes/aerial, low shooting/tackling/dribbling/defending
  - DEF: high defending, good aerial
  - MID: no attribute raised or lowered
  - FWD: low tackling
- **Age**: 17–35, most often 23–26 and seldom over 32; one slot per position group is kept for a player of 17–21. Attribute ranges are scaled by age (younger = lower ceiling, older = higher but declining)
- **Condition**: Starts at 75–99

### Definition Files

Two definition files drive generation, and either can be overridden by dropping
your own copy, in JSON or YAML, in `<app-data>/data/`:
- `default_names.json` — name pools keyed by country code
- `default_nations.json` — the nations generation builds a world from: city
  pools, naming style, division count and strength per nation

A copy that is missing, has a parse error or cannot drive generation (no usable
names, a nation with no cities) is skipped for the next source: the bundled copy,
then the same files compiled into the binary, so generation always has a working set. See [DEFINITIONS.md](DEFINITIONS.md).

---

## Finances

Club cash is an append-only journal (`post` / `post_all`). `Team.finance` is a cache of that sum.

| Field | Description |
|-------|-------------|
| `finance` | Cached cash balance (can be negative). Cash moves only through the journal. |
| `wage_budget` | Cap on committed weekly wages (player + staff, loan-split): a club's bill may reach 110% of it and no further, and a club already past that may keep or lower the bill it has but not raise it, the same for the player's club and every AI club, except that a deal the club needs to keep its squad at the floor in a position group may take the bill past the cap (the squad-floor waiver: `contract_wage_policy::verdict_for_bills` allows it after the cap check fails, and it is the only way past the cap for a club that is not in debt). An AI club with a balance below zero is held to 100% of the budget, with exceptions of its own ([Clubs in debt](#clubs-in-debt)). An AI club's budget is set again at each season's end, after the squad turnover, by the rule world generation used (its bill over 93-95% usage by reputation) from what its active players are worth at their ratings and ages and its staff's wages (`ai_wage_budget`; a loaned player is split between borrower and parent as the bill splits him). The player's club's budget is not restamped from its squad: the finance lever sets it. At every season's end every club's budget also follows what the club earns (`wage_budget_income`): it is the lower of its ceiling (an AI club's squad figure above; the player's own budget, so income never raises it) and the higher of 85% of the club's weekly income over the last 52 weeks and 90% of the budget it had, so income trims a budget by at most a tenth a season (an AI club whose squad is worth less than that falls to the squad figure). When the player's budget falls, the board sends one message with the old budget, the new one and what income supports. |
| `transfer_budget` | Board season limit for transfer fees. Settlement does not change this scalar. Available room is the limit minus reserved pending-registration fees minus net settled `TransferFeeOut`/`TransferFeeIn` this season (from journal index `last_season_rollover_journal_len`, falling back to dates after the last season's end, `end_of_season::last_rollover_on`, without a cursor). Sale proceeds raise available room through negative net spend. End of season sets a new limit at 15% of cash for clubs in finished leagues. Wage permission is not refilled at season end. Clubs whose league is still playing keep their available room by folding settled spend into the stored limit before the season cutoff advances. A fee posted on the rollover calendar day after that cutoff still counts toward the new season. |
| `season_income` / `season_expenses` | Gross in/out caches maintained from journal posts |

Stored `Player.wage` / `Staff.wage` are weekly euros. Monday deducts those amounts (loanees split by `wage_contribution_pct`). Hiring staff commits the wage against the board's 110% policy and posts nothing; payday is the cash event.

The format-11 upgrade sets the journal cursor just after the last post dated on or before the rollover day, or at zero if no such post exists. It then adds net settled fees back to the stored remaining amount once. Emergency board support can only cut available room, leaving agreed fees covered.

`reallocate_board_envelopes` moves weekly wage permission against the transfer limit (`+Δ` weekly wage ⇔ `−52Δ` transfer) without posting cash. The wage limit must stay nonnegative. The transfer limit may be negative if it still covers net settled spend plus agreed `PendingRegistration` fees. For example, after €200,000 in sales, a limit of −€35,500 leaves €164,500 available before reservations.

Gate income is paid for each completed home fixture in any competition. Sponsorship and prize money also post through the journal. The Finances tab reads `get_finance_snapshot`.

Every club, the player's included, is also paid a **standing commercial income** every Monday (`ofm_core::finances::commercial`, one `CashKind::CommercialIncome` post per club per week): sponsorship and merchandise/membership, each a floor plus a share that grows with the club's reputation, and broadcast money by division (the first division is paid most, from the second down less; a club in no listed division is paid the lowest). The division is the club's rung on its country's league ladder (`end_of_season::ladder_tiers`, the ranking prize money uses), so it holds in every save. A reputation-500 club in a top flight is paid about 77,000 a week, one of 200 in a fourth division about 40,000. A sponsor deal the player signs from an offer or a pitch is a separate source, paid on top as a sponsorship; the standing income is not changed by it. The finance snapshot's weekly recurring income counts the standing income, so runway and the board's pressure see it.

A club's wage budget follows what it earns. Once for each league season a club finishes, when its league is settled for the next one, the budget is `min(ceiling, max(85% of its weekly income over the last 52 weeks, 90% of the budget it had))`: the ceiling is what an AI club's squad is worth, and for the player's club the budget it has, so income only trims the player's budget and never raises it, and income trims a budget by at most a tenth a season (an AI club whose squad is worth less than that falls to the squad figure). Income is the gate, prize money, sponsor deals, marketing campaigns (net) and other income over the window, plus the standing commercial income at the rule's value for each week; a game under half a season old has none to follow. A club with no league season finished since its last budget keeps it, so a change of job cannot trim one season twice; the two halves of a split season share a year and set one budget between them. A save made before this rule records the day it was first loaded, and no budget is trimmed until its journal holds a year from that day. Renewals and asks are unchanged: the board's 110% cap on a budget that follows income is what stops a club renewing at wages it cannot pay. The player's club is trimmed by the same rule, and the board writes to say so.

A club's stadium capacity follows its reputation (`ofm_core::stadium_capacity`): 10,000 seats at reputation 0 rising in a straight line to 80,000 at 1000, within 10% either way (so two clubs of one reputation differ), quoted to the hundred. A club of reputation 500 has about 45,000 seats, one of 200 about 24,000, one of 900 about 73,000. The same function sizes the grounds of a new world as it is built and, once, those of a save made before the rule (save format 10): **every club in an older save is resized, the player's club included**, so a ground an older save drew at random becomes the size its reputation gives. Nothing already paid is changed; the gate paid from then on uses the new size. A club keeps its ground when it changes division or its reputation moves.

A career started from a world file (a world exported from a career or written in the World Editor) keeps the grounds the file stores: a world file counts as authored, like the stadium capacity a package will be able to carry, and is not resized. A world file made before this rule still holds the old random grounds. The same is true of a save brought over from the old single-file `saves.db`: it is created at the current save format, so it was never resized, as it was never upgraded by any earlier format step either.

---

### What the board holds against a manager

Every manager, the player's included, is judged by the same rule (`board_judgement/`,
`board_expectations/`):

- **Results.** A league match moves the board by the points taken against the points the two clubs'
  ratings made likely.
- **The season.** The board asks for a place in the table or a number of points, and either one
  meets it. It never asks for a place in the drop zone, nor for last place where nobody goes down.
- **Money.** After a manager's first 13 weeks at the club, the board takes points off each week that
  the club's cash is running out. It also does while the wage bill is over 110% of the wage budget,
  if the club neither earns what it spends nor has cash for 13 full weeks. Money costs a manager at
  most 15 points a season at one club. A bill of up to 110% costs nothing, since the board lets the
  manager commit to it.

Between seasons the board's satisfaction moves 30% of the way back to 50.

---

## Transfers

The transfer system provides a market for buying, selling, and loaning players.
Each day the window is open, every AI club gets one turn in an order drawn from the career seed and date, regardless of how the save lists the clubs.
The market completes at most two transfers between AI clubs per day, but later clubs can still make transfer and loan offers for your players.

### Player Transfer Status

Each player has:
- `transfer_listed: bool`: whether the player is available for transfer
- `loan_listed: bool`: whether the player is available for loan
- `transfer_offers: Vec<TransferOffer>`: pending offers, and closed ones for `CLOSED_OFFER_RETENTION_DAYS` after. An agreement stamps `wage_offered` with the buyer's standard wage so delayed registration uses the frozen wage. A stored 0 still means "use the standard terms on the registration day".

### Market value

A player's market value is what he is worth from his rating and his age
(`contracts::player_worth`): the square of his rating times 500, times 1.5 up to 23, 1.2 up to 28,
0.8 up to 32 and 0.4 after that. It is stored on the player and updated on three occasions
(`contracts::refresh_market_values`):

- once a year, after players have aged, developed and retired and the academies have taken their
  recruits (see [The season's end](#the-seasons-end));
- as 1 January and 1 July begin, whether the day before was simulated or ended with a live match, so
  nobody can bid or use a loan's buy option at the old value on those days. A career that opens on
  one of them is valued as it opens. The missed matches played before a career opens update nothing.

Between them it does not move, whatever training does to the rating. Offers already made keep their
fee.

An author's price keeps its proportion: the game notes what the player was worth when the career
opened (`Player.authored_value`) and moves the price by as much as his worth has moved. How it knows
that a price is an author's depends on where the player came from:

- A `value` written in a package always is, 0 included: he stays at 0.
- A world file exported from a career carries the note, with the worth it was first measured from.
- Any other world file, and a save from before values followed the player, does not say who set a
  value. One the formula cannot give at any rating and age is taken for an author's. One it can give
  is taken for the game's own, even if an author wrote it, and so is 0: the next update replaces it.

What a player asks for, the talks about it and the wage budgets computer clubs get at a season's end
are worked from his rating and age on the day, never from the stored value, so an update changes none
of them. An author's price can still count through the opening wage: a player whose package gives a
`value` but no `wage` starts on a wage sized from that value. The club's opening wage budget is worked
from its wages, and a renewal never asks for less than 75% of the wage he is on.

#### What a current scout report shows

For a player at your club or in your division you see the stored value and his exact wage request.
For anyone else you see ranges unless you have a current report. A report from before the last
season rollover is out of date.

A current report gives one figure for each. If his rating still matches the report, you see the
stored value and his exact request. If he has improved or declined, both figures use the rating
your scout saw at his natural position and his age today. An author's price keeps its proportion,
including a price of zero. His wage request still reflects his morale and your club's standing.

A new bid opens at the value you see. The projected wage bill and board warning use the request
you see. A free agent's opening offer uses it too. The seller, the player and the board judge the
offer on their own figures, so an offer that looked good in the report can fall short.

### Loan talks

Clubs judge a prospect by his age on the day of talks and his current rating.
He qualifies through age 20, or through 21 if rated at least 65. He draws more
interest, his club can ask for a smaller wage share, and both clubs put a higher
price on a buy option. With at most three appearances, a prospect gets no option
in an incoming offer. Other players through age 22 can still earn a smaller
wage concession from the borrower. The opening loan list breaks ties on birth
date by lower rating, then player ID. Actual growth on loan still depends on
the player's hidden potential.

### Transfer Views (Frontend)

The `TransfersTab` provides 3 views:
- **Players**: the transfer market, free agents and loan-listed players, with filters
- **My List**: players you've listed for transfer/loan
- **Offers**: incoming and outgoing transfer offers

---

## The Squad Floor

A club never runs out of players. `ofm_core::squad_floor` holds the one rule: every club keeps at
least **15 senior players** registered (`MIN_SENIOR_PLAYERS`), and within them at least **2
goalkeepers, 4 defenders, 4 midfielders and 2 forwards** (`MIN_PLAYERS_PER_GROUP`). Injured players
count; players out on loan count for their borrower; academy players do not — they are what a
short club promotes.

**The game never creates a player, or money, for a club** — the one way a player comes into the
world is the season-end [youth intake](#youth-intake), into academies. A club short of the floor is
filled only from players who exist: its own academy and the free-agent market, on wages the club pays
even if its balance goes negative. The player's club promotes from its academy first; a computer club
gives the place to the better man, as in its planning below. When neither has anyone, the gap is reported (logged for an AI
club, an inbox message for the player's club) and the day still finishes.

Every way a club can lose a player answers to the floor:

| Source | What happens |
|---|---|
| Sale, loan, contract termination | Refused if it would take the club below the floor, in the player's group or in all (`be.error.squadFloor.wouldLeaveShort`, `…wouldLeaveSeniorsShort`). Checked before an offer is marked agreed, and again when a scheduled deal falls due — a deal struck with players to spare lapses if the club has since lost them. The AI market does not shortlist a player whose club cannot sell him. An academy player can always leave. |
| Contract expiry | AI clubs renew their own players first (`ai_contracts`, on each club's weekly review day, through the same offer and acceptance rules as the player's renewals). |
| Ordinary AI squad planning | On the same review day an AI club keeps one senior above the minimum in each group and 18 seniors in all (`PLANNING_TARGET_SENIORS`). Each place goes to its best youngster or to the best free agent it can pay, as [Who gets a place](#who-gets-a-place) says. This is what keeps the emergency below from ever firing. The clubs planning on one day, and all of them at the season's end, take turns in an order drawn from the career seed and date, so the save's club list doesn't decide who gets a free agent. |
| Expiry, retirement, loan returns — anything that cannot be refused | Once a day, after those steps, an AI club still below the floor is topped up — the emergency, recorded in the runtime-only `Game::squad_floor_top_ups`. Several short clubs take turns in a drawn order too. The player's club is **not** filled for: it gets an inbox warning per shortage, once per season, shortage and count. |
| Kick-off | Every club fixture passes `live_match_manager::prepare_kick_off` (the player's own matches through `kick_off_live_match`). An AI club still short is topped up and logged. The player's club is topped up only if it cannot field a side at all (fewer than eleven seniors, or no senior goalkeeper), and is told who came in and what nobody could fill. |
| Loading a save, building a world | The same repair: AI clubs topped up, the player's club warned — unless it plays today, when kick-off handles it. |

For a senior, the board's wage policy yields in exactly one case (`contract_wage_policy::wage_policy_verdict`):
when the club would be below the floor without the player. That rule is shared by the manager's
renewals and free-agent signings, the assistant's delegated renewals, AI renewals and planning, and
the top-up; the manager is told when it applied.

### Who gets a place

A computer club with a place to fill compares its best youngster in that position group with the best
free agent who will join for what it may pay (`squad_planning::filling_a_place`). The free agent gets
the place if he is rated higher and has at least as much potential; otherwise the youngster does. Nobody
under 16 is promoted or signed unless the club would be below the floor without him, and then a free
agent that young only when nobody else comes.

A lower club, one of the third of all clubs with the least reputation, may also take a youngster of
another computer club who is in his last academy season and would leave the game at the end of it. He
must be better than its weakest senior in the group. He leaves his club for nothing. The player's
academy is never searched this way.

Lower clubs also look at the free agents once a week, on their review day, without a gap to fill
(`squad_planning::weekly_search`). A club looks only while it has fewer than 22 seniors and its balance
is not negative. It signs at most one player: one of 16 or older who has been without a club for 30
days and is better than its weakest senior in his group, or is A tier (77) by rating or potential. His
wage must fit within the club's cap, and the squad-floor exception does not apply.

**What they are paid.** A club whose bill is over its wage budget signs free agents only for the
minimum of 500 a week, and a free agent accepts that after a year without a club. Only a club that would
be below the floor without him pays what he asks. A free agent who is A tier by rating or potential
asks for less every day he waits, in a straight line down to 500 after a year
(`contracts::expected_wage`), whichever club asks, the player's included. Until the player's club has a
current report on a free agent who has waited, the wage range it is shown covers both a discount and
none, unless his value alone proves him A tier: the discount would give a hidden potential away.

**Staying for less.** When a computer club wants to keep a player and cannot pay what he asks, he
settles at the club's last review before his contract ends (`contracts::keeping`): for the most that
keeps the bill within 110% of the wage budget, or, at a club past that, for a wage no higher than he has
now. If neither works he leaves. The player's own renewals are talks as before.

### Clubs in debt

Two rules hold for a computer club while its balance is below zero. The player's club is never under
them, nor are its delegated renewals.

- **The budget is the limit** (`contract_wage_policy::WageLimit`). After a renewal, a signing, a
  purchase or a loan the wage bill has to fit 100% of the wage budget instead of 110%, and a wage no
  higher than today's does not pass by itself. Three deals go past that limit besides the squad
  floor's: a player already at the club may stay for 500 a week, since anyone else would cost as much; a
  free agent who joins for 500 may fill any open place in the squad
  (`ClubWageFacts::may_fill_a_place`), whether or not somebody is about to leave it; and a player nobody
  replaces at his last review may stay for no more than he has now.
- **Somebody cheaper takes his place** (`contracts::keeping::settle_the_last_reviews`). This is decided
  at the last weekly review before a player's contract ends, and not earlier. Until then a player whose
  ask does not fit gets no offer, and the club's squad planning counts him as there, so nobody is signed
  for his place. That holds for the planning all clubs do at a season's end too, whatever day their own
  review falls on.
  - At the last review a player who fits the budget renews as at any club, for his ask or for the most
    that fits. Besides the players it would want anyway, the club looks at everyone whose place would be
    open without him, because several contracts can end in the same week.
  - A player the club wants and can't pay is set aside. When every club has reviewed its contracts, the
    clubs with somebody set aside take turns in an order drawn for the day, since they compete for the
    same free agents. Each decides about one player at a time and counts afresh who stays. A borrowed
    player counts until the week his loan ends.
  - If his place is filled without him and the squad floor does not need him, he goes. A place is open
    while the club has fewer seniors than its squad planning aims for, in his position group or in all.
  - Otherwise, if a free agent of his group joins for 500, the club signs him, and the lowest rated of
    those set aside in the group goes, academy players included. So the better of two players stays only
    if there is still a place for him: where the new man takes the last one, both go.
  - If nobody comes, he stays: for what he asks, over the budget, when the club would be below the squad
    floor without him, and otherwise for no more than he has now, which can also be over the budget.
  - A signing can fill the place of a borrowed player who goes back that week. If the club would then be
    below the squad floor without the player who was to go, he stays.

The new man signs in the last week of the old contract, so the club pays both for at most six days.
Another club can sign the free agent first, and then the club keeps its own player.

While a club in debt is sure of the squad floor until its next review, its planning pays no free agent
more than fits the budget, except the 500 above.

The nightly `settled_distribution` fails when more than sixteen of the 439 computer clubs are below zero
after twenty seasons. `season_harness::debt` and `tests/measure_economy.rs` measure how clubs get into
debt and out of it.

Staff hires, youth recruits on 500 and the squad floor's emergency are as at any other club.

## The season's end

The end-of-season screen comes when every division of the manager's country has finished. The two
things that follow from it keep their own dates (`ofm_core::end_of_season`).

**The world's yearly work** (`world_year::run_the_worlds_year`) happens to every club and player at
once: a year of growth, the retirements, staff retiring and being hired, every AI club's squad
rebuilt, the youngsters of 21 nobody promoted leaving, the youth intake and new market values. For a
manager who stays in one country it is part of each season's end, however long the season was. A
manager who moves gets the next season's end at another time of year, so the work keeps its old date
instead: it runs in the day loop twelve months after the last run, even in the middle of the new
country's season. If the new country's season ends within 30 days of that day, the work moves to that
season's end and stays there. So a move makes no player develop twice in a year or skip one. `Game::world_year` records which country decided the
last run; `expected_yearly_run` gives the day the next one is expected. Once that country's season
has ended without the work, because the manager was abroad, the next run stays on its anniversary,
also for a manager who goes home before it.

**Foreign leagues close on their own last day** (`closing`). The day ends after the boards
have reviewed finished tables. Once the country has finished its leagues, playoffs and domestic
and regional cups for that season, the game settles its leagues together. A cup already drawn
for next season does not delay them. The cup brackets keep their own renewal dates. Countries
that exchange clubs wait for one another. If the manager follows one of them, both wait for the
end-of-season screen. The same rule applies while the manager is out of work.

Each league records awards and credits managers when it enters the archive. The player's own
record takes his club's leagues at his season's end. Each half of a split division counts on a
manager's record, and winning one is a trophy, but the division pays one prize after both halves.
The clubs get their new budgets, promotion and relegation
take effect and the next league fixtures are drawn for the usual opening dates, at least 28
days away. An older save with a finished country waiting closes it on the first day played.
Only the figures for the closed leagues are cleared. Career rows and season totals still turn
over on the manager's screen. A retirement review already owed from the yearly run can finish
when the league ends.

**A renewed league shows its final table until it kicks off** (`final_table`). Its own table is
empty from the evening the season ends, so Tournaments, Schedule's Standings and the agents'
`info_standings` show last season's until the new season has a result. All three ask
`final_table_on_show`. The mark says it is last season's and gives the day the new season starts.
Tournaments shows that season's results and scorers with it. The marked places are the clubs that
changed division. In a split season both halves show the one that ended last. A cup shows its own
draw. A career that kept no record of that season shows the league's own table. A club that changed
division still has the table it finished in as its own (`clubs_table_on_show`): Tournaments opens
on it, and `info_standings` answers with it, until the club's new league has a result.

Contracts expire on their own dates, including 30 June. Loans return on their agreed dates.
Squad planning keeps its weekly and yearly runs. The transfer window still follows the
manager's league.

A continental cup in play keeps its field. A finished one renews at the rollover if its
feeders have finished. Otherwise it draws four weeks before opening. When a feeder has
restarted, its last finished table and cup winner still decide places. A club drawn into
one cup keeps that place when another cup sharing its berths draws later.

In a career's first year a feeder can have no finished season of the career yet: Argentina's or
Brazil's, in a career that opens at home. Its league places then go by the records its clubs
keep of the league's last season before the career (`last_order_on_record`). Only records of
that league and that one season count, and they stop at the first place nobody is known to have
taken. No past cup winner is kept, so a berth for one stays empty. A world with no past has
no such records, and its league sends nobody by results.

When more clubs qualify than the cup has places, each region whose results feed the cup gets an
even share of them: two for Europe and two for South America in the generated world. A share goes
by league finish, champions first. A cup winner counts as a runner-up unless it finished higher in
a qualifying place. Reputation only decides between clubs with the same finish. Places that do not
divide evenly, or that a region cannot fill, go to the best finishers left. When fewer clubs
qualify, all of them play and the clubs of highest reputation in the cup's regions fill it. The
first edition of a generated world's cup has no results to read: it takes the two clubs of highest
reputation from each region.

The draw lists the clubs that qualified by reputation, then the clubs that fill the field, also by
reputation. That order decides byes, first-round ties and groups.

### World Cup

The draw uses the year the next league season opens. A December finish in Brazil
can therefore draw the following June's World Cup. A manager out of work follows
the same league as on the season screen. The first match is on 1 June or two days
after the draw, whichever comes later.

A move can skip both Brazil's December screen and England's spring screen. In that
case the old country's season end or the yearly run can draw the coming summer's
finals. The yearly work keeps its own date. A tournament already on the calendar
keeps its draw. After the final, the champion's record prevents a second draw.

Before the draw, the game plays any remaining qualifiers and playoffs to decide
the field. A career without a qualifying campaign uses squad strength and regional
places. Club fixtures move clear of the whole tournament, including
the knockout rounds that have yet to be drawn.

## Player development and retirement

The yearly work applies one year of development. When it comes with a season's end, that first
records career ratings and potential.
The player's age, position and individual curve still determine his development. Scout reports
from before that day [stop giving a single value and wage request](#what-a-current-scout-report-shows).

A player whose league is still running keeps playing. His retirement is reviewed on the day that
league closes. In a split season both halves of the oldest started year must finish. This also
covers older saves where the next Apertura has already started by then.
Loans follow the borrowing club. Free agents and players outside a league keep the usual review.
A player picked for a World Cup that is on the calendar and not over yet is not reviewed before it
is. The finals a season's end puts on the calendar itself are drawn after its reviews, from the
players who are left.

A review is judged on this season's matches and those of every season's end since the last yearly
run. In a career that never moves that is one season. A season's row in a player's career is not
split by date, so it is not always exactly a year: when the last run came on its anniversary, in the
middle of a season, the matches of that season from before it count in the next review too, or none
of that season's do if two season ends have come since.

A review can wait only for one yearly run. If a move, a change of manager's club or a delayed
schedule leaves the player in another unfinished season, the next run reviews him anyway. The save
keeps that obligation with his season stints. Contracts still expire on their own dates.
AI clubs rebuild after the yearly retirements and before youth intake, and those that lose a player to
a review held when a league closes rebuild that day. The user gets a warning if their club falls below
the squad minimum.

A retired player can come back as a manager. He starts with a reputation of 290 to 700: his final
rating decides it, and his playing career adds the same 90 points to everyone's
(`manager_reputation::retired_player_reputation`), however many of its seasons are on record.

### Leaving the game early

Two kinds of player leave without being old, because no club wants them (`ofm_core::leaving_the_game`).
Both leave in the yearly work, and both are archived as retired.

**A youngster of 21.** Whoever is still in an academy when the yearly work runs and is 21 by then has
had his last season there. He becomes a senior at his club, the player's included, if his rating or
potential is 77 or more, or if another club paid a fee for him. Every other one leaves the game, after the
computer clubs have planned their squads and had their last chance to promote him. A youngster whose sale
is agreed and waits for the transfer window stays too, whichever clubs made the deal. So does one on
loan, or due to go, whom the player's club owns or has borrowed: nobody can promote him while he is away.
One whom a computer club lent to another still leaves.

An academy season ends with the yearly work, not with a league. After a manager's move abroad that is
the anniversary, so a season's end that does not run the work lets nobody go, and nobody is judged
twice in a year.

The player's own youngsters leave only with notice. 90 days before the academy season ends a letter
comes about each who will be 21 or older (`ofm_core::last_academy_season`), and he goes only if it has been
sent. It gives the day the yearly work is expected on, as an approximate one, and his age on that day.
A manager who takes a club with fewer than 30 days left gets no letter, and the youngster stays another
year. No letter comes either about one whose sale is agreed, or whose loan runs until that day or longer.
The letter says the same about everyone, also about those who will move up by themselves, so it tells
nothing about anyone's potential. After the yearly work a second letter names everyone who left.

**A free agent nobody signs.** One rated under 70 retires after 600 days without a club, and one rated
70 to 76 after 965. For one released at the end of June that is two and three whole seasons. One
released in the first weeks of a season has missed almost all of it, and it counts. They are counted in
days so that a manager's move to another country costs nobody a season. One who is 77 or more by rating or potential never retires for
waiting. A free agent of 33 or more has the review of his age first, like everyone, and that one
heeds neither his waiting time nor his nation. If it leaves him in the game he still goes once he has
waited too long.

No free agent retires for waiting while there are four or fewer free agents for each club in the world.
When there are more, the longest waiting go until four for each club are left.

Nobody of either kind goes who would leave his nation with fewer than 18 players. The longest waiting
free agents go first, then the oldest youngsters, until it has 18. Whoever stays is judged again the next
year; a youngster stays in the academy until then.

Neither kind goes while picked for a World Cup that is on the calendar and not over yet. The next yearly
work decides.

A player a package author made is marked when the career starts (`Player::protected_from_leaving`), and
so is everyone in a career that started from a world file or before this rule. The marked ones never leave
for either reason: at 21 they become seniors. They retire of age like anyone else.

Whoever leaves before he is 23 becomes neither a manager nor a scout.

## Youth Intake

Every club, the player's included, takes new youngsters into its academy once a year, as part of the
yearly work (`ofm_core::youth_intake`). Without it a world only loses players: more leave than come,
the academies the generator seeds are empty within a few seasons, and the free-agent pool drains
after them.

The rule is one pure function of a club's academy, `youth_intake::plan_for`: a club takes what it
lacks of an academy of **1 goalkeeper, 2 defenders, 2 midfielders and 1 forward**
(`ACADEMY_TARGET_PER_GROUP`), never fewer than **one** youngster a season (`MIN_INTAKE`) nor more
than **three** (`MAX_INTAKE`). A keeper comes first when the academy has none; after that the
thinnest groups. The plan says how many and where they play, with no randomness, so an academy
cost can be attached to it later. No money moves today.

`apply_youth_intake` then takes each club's intake (`take_youth_intake`, one club at a time). The
youngsters are all 14 on the day they join, and their potential does not drift before they are 16. A
club has seven years to pick each of them. They are drawn from
the save's own seed (`Game::rng_for("youth-intake/<club>", date)`), so a replayed yearly run takes
in the same youngsters and two careers from one package do not. Each joins on a contract that
starts that day, recorded in his history as a signing from no club, with a free shirt number. It
runs after every other change to the squads, after aging, retirements and every AI club's rebuild,
so the rebuild cannot promote a youngster on the day he joins.

**A club can always sign its recruits on the youth minimum** of 500 a week, the player's club and AI
clubs alike, however far over its wage limit it is (the maintainer's ruling, 29 December 2026, #1694).
A recruit is offered what he asks first, if the board's wage rule permits it
(`contract_wage_policy::joining_wage_policy_verdict`, which counts his whole wage as new to the bill,
the season's earlier recruits already on it); otherwise he joins on the minimum. So a club always
takes its whole plan. The exception is the intake's alone: seniors, renewals and transfers keep the
wage rule. No money moves for an intake, and the player's club is told who joined
(`be.msg.youthIntake.body`). `bodyPartlyRefused` and `bodyAllRefused` stay in the locales only for
messages in saves from before the ruling, when the board could turn recruits away.

It matters because many clubs are over the limit. In the shipped world, over twenty seasons on two seeds
(`season-harness/tests/measure_wage_budget.rs`, ignored), 26 to 61% of the AI clubs are past 110% of
their wage budget just after each rollover from the third season's on, with a median bill of 0.97 to
1.13 of the budget. A save made before the wage limit became one total (#1535) is simulated, not loaded
(`season-harness/tests/measure_upgraded_save.rs`, ignored): the shipped world is played for three
seasons, then each AI player's wage is scaled by 1.28 through a recorded renewal and each AI club's
budget is set to a 1.65th of its bill. AI clubs of its 439 that took no youngster, and their median bill
over budget, after each of the next eight seasons:

| Season | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|
| Took none, before the ruling | 439 | 198 | 120 | 145 | 81 | 87 | 73 | 93 |
| Took none, now | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Bill over budget, before | 1.19 | 1.13 | 1.14 | 1.05 | 1.04 | 1.05 | 1.08 | 1.03 |
| Bill over budget, now | 1.19 | 1.11 | 1.11 | 1.02 | 1.04 | 1.06 | 1.12 | 1.04 |

`tests/squad_floor_seasons.rs` fails if any club, the player's included, ever takes no youngster at a
season's end.

Measured in a trial of these rules on the shipped world (440 clubs, twenty seasons, two seeds): it opens
with about 13 900 players and stays between 13 000 and 14 500. The clubs hold about a fifth more players
after ten seasons than at the start, and the free agents fall from 3 800 to between 1 200 and 2 300.
Since a new world's ages have their peak at 23 to 26, many players retire around season ten: over eight
seeds and twelve seasons the world then goes down to about 12 900 players and 1 050 free agents, and
grows again. `tests/squad_floor_seasons.rs` asserts wide bounds on the population of a compact world over
twelve seasons on three seeds, and the nightly `settled_distribution` that the shipped world never has
fewer than two free agents per club.
