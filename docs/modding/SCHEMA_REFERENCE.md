# Schema Reference

Every data file in a `.ofm` package must have a top-level `"schema"` field that identifies what kind of entity the file contains. This document describes every schema, every field, and valid values.

All field names use **camelCase** in JSON/YAML (e.g. `shortName`, `playStyle`, `seasonStartMonth`).

---

## Adding a field to a schema

The Rust `*Def` structs are the format. Everything else that describes it is
generated from them or checked against them, nested fields included, so a field
cannot be added in one place only (`kitPattern` was once a real, loadable field
that no document mentioned):

```text
Rust  *Def struct                                  ← the format
  ├─ src/store/generated/*.ts                      ← the World Editor's types, generated
  └─ generator::schema_field_paths                 ← every field, by path
       ├─ scaffold::entity_template                ← ofm-cli add / the skeleton
       ├─ ofm-cli schema <entity>                  ← the annotated text
       └─ this document
```

Each step fails until you do the next:

1. Add it to the `*Def` struct with `#[serde(default)]` (old packages must keep
   loading). `generator/schema_fields.rs` stops compiling, because its struct
   literals are deliberately exhaustive.
2. Add it there, and a top-level field to `entity_template`, until the parity
   tests pass.
3. Document it in `ofm-cli`'s annotated `SCHEMA_*` text and in the table below:
   `the_annotated_schema_...` and `the_schema_reference_...` in the CLI's tests
   name whatever is still missing.
4. Regenerate the World Editor's types:
   `OFM_UPDATE_TS_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml --test wire_types`.
   `npm run build` then fails wherever the editor builds an entity without a
   field the format always writes, or sets one to a value it does not take.

## File Format Rules

- Supported formats: `.json`, `.yaml`, `.yml`
- A file can contain **one entity** (fields at the top level alongside `schema`) or **many entities** in an `items` array
- JSON comments are not supported (use YAML for commented data)
- The loader walks the package directory recursively — directory names do not matter
- At most **one `world` entity** is allowed per package
- The parser ignores fields it does not recognize. The World Editor and `ofm-cli validate` report them as warnings. Supported older spellings such as `short_name` for a team's `shortName` still load without a warning.

**Single entity:**
```json
{ "schema": "team", "id": "my-club", "name": "My Club FC", "city": "London", "country": "ENG", ... }
```

**Multiple entities (items array):**
```json
{
  "schema": "team",
  "items": [
    { "id": "club-a", "name": "Club A", ... },
    { "id": "club-b", "name": "Club B", ... }
  ]
}
```

---

## `world` — Package Manifest

The package manifest. Place this in `package.json` (or any file with `"schema": "world"`). Only one world entity is allowed per package.

The World Editor and `ofm-cli new` write `CC0-1.0` for `license`, `0.3.0` for `gameMinVersion` and the current calendar year for `baseYear`. The Default column describes how the game reads omitted fields in existing files.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Stable slug used as the install key. Use lowercase letters, numbers and hyphens. Other characters can load too; the [end of this section](#package-id-rules) says what is refused. Example: `"bundesliga-2026"`. Must be unique. |
| `name` | string | yes | — | Human-readable display name. Example: `"Bundesliga 2026"`. |
| `description` | string | no | `""` | Short description shown in the world selector. |
| `version` | string | yes | — | Semantic version. Example: `"1.0.0"`. Increment on each update. |
| `author` | string | no | `""` | Author name or username. |
| `license` | string | yes | — | [SPDX license identifier](https://spdx.org/licenses/). Examples: `"CC-BY-4.0"`, `"CC0-1.0"`, `"MIT"`. |
| `packageType` | string | no | `"database"` | One of: `"database"`, `"patch"`, `"assets"`. Omitting it is fine — it resolves to `"database"`. Only an explicitly empty value (`""`) is rejected. Text outside the list gets an [`unknownPackageType` warning](CLI_REFERENCE.md#ofm-cli-validate-path). |
| `gameMinVersion` | string | no | `""` | Minimum OFM version required, with all three numbers. Example: `"0.3.0"`; `"0.3"` cannot be read. Empty = no requirement. Validation and the installer both refuse one they cannot read, with `unreadableGameVersion`. A career can still start from a package folder or an installed package that has one. |
| `formatVersion` | unsigned integer | no | `0` | Package format. New projects use the current value shown below. Older values still load. A newer value fails validation with `unsupportedFormatVersion`. |
| `baseYear` | integer or null | no | `null` | The year the package is about. It does not set the year of a career, which opens in the year the player picks, or in the current year when none is given. Only a world built outside a career and without a year, as when the game looks into a package folder, is built for this year: a year before `1900` counts as `1900`, and one after `2999` as `2999`. Example: `2026`. |
| `defaultFollowedRegions` | array of strings | no | `[]` | Region ids to tick when the player chooses a club. |
| `defaultFollowedCompetitions` | array of strings | no | `[]` | Competition ids to tick when the player chooses a club. |
| `logo` | string or null | no | `null` | Relative path to a package logo image bundled in the package. |
| `fallbackLeague` | object or null | no | `null` | Overrides for the league auto-generated when a `database` package declares teams but **no** competitions. See below. |

### What a new career follows

Following a competition controls news and inbox messages. These settings never change match dates, results or tables.

Each id must be valid in the package or merged stack. A competition can still be missing from the built world, for example when fewer than two clubs qualify. The game ignores missing competitions and regions that no built competition has as its `regionId`. It treats a list with no remaining ids as empty. In a stack the packages' lists are joined, so one package that suggests a competition limits what the whole stack ticks.

- With both lists empty, the game ticks everything.
- With only regions, it ticks the competitions whose `regionId` is on the list.
- With any competitions listed, it ticks those competitions. It keeps any listed regions on and adds each competition's own region and its `requiredRegionIds`. Adding a region this way leaves other competitions there unticked.

The chosen club's region, its competitions and the regions they need stay ticked. The player can change the other choices before starting. The World Cup and qualifying still join the list when their schedules are published.

Older packages call the two settings `defaultActiveRegions` and `defaultActiveCompetitions`. Those names still load, and saving the package in the World Editor writes the current ones. Give each setting once: a manifest with both names of one is refused with `invalidEntity`, ``duplicate field `defaultFollowedRegions` ``.

### `fallbackLeague` overrides

When a `database` package defines teams but no competitions, the engine synthesizes a single-division league over all teams so the world is still playable (and raises a notice). This object lets you shape that league. Every field is optional; an omitted field uses the built-in default.

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `name` | string or null | localized "Default League" | Display name, used verbatim. |
| `legs` | integer or null | `2` | How many times each pair meets. One of: `1`, `2`. Other values are ignored. |
| `scope` | string or null | `"Domestic"` | One of: `"Domestic"`, `"Regional"`, `"Continental"`, `"International"`. |

If you define your own competitions, this object is ignored.

You do not have to write this by hand — the World Editor exposes all three fields in its **Metadata** section (see [Metadata Section](PACKAGE_EDITOR.md#metadata-section)).

**Example using the current package format**

Use the `formatVersion` that `ofm-cli schema world` prints for your build.
Omitting it gives the same result as writing zero. The game does not upgrade it.
When you combine packages, the highest format version must be supported.
Change `version` when you publish an update to your own package.

```json
{
  "schema": "world",
  "id": "my-league-2026",
  "name": "My League 2026",
  "formatVersion": 1,
  "version": "1.0.0",
  "license": "CC0-1.0",
  "packageType": "database"
}
```

`id`, `name`, `version` and `license` are enforced by validation: a manifest
missing any of them is reported as `be.error.package.missingId` (for `id`) or
`be.error.package.missingMetadata` (for the rest), in `ofm-cli validate` and in
the World Editor alike. `packageType` is checked too, but omitting it resolves
to `"database"`, so only an explicitly empty value fails.

The installer uses `id` as the install key. It also gives `ofm-cli pack` its
default filename. Choosing a different output path leaves the install key unchanged.
Packing fails if a manifest is present but lacks required fields.

#### Package id rules

Because it becomes a filename, the `id` must be a plain one, or validation
reports `be.error.package.invalidPackageId`: it cannot start with a dot, end
with a dot or a space, contain `/`, `\`, `..`, control characters or
Windows-reserved punctuation (`<`, `>`, `:`, `"`, `|`, `?`, `*`), exceed
251 bytes, be a Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`,
`LPT1`–`LPT9`, `COM¹`–`COM³`, `LPT¹`–`LPT³`, in any case and with any extension),
or be `assets`.

---

## `team` — Club Definition

Defines a football club.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Stable slug used to reference this team in players and competitions. A missing or empty one is refused with `missingId`. Example: `"manchester-city"`. |
| `name` | string | yes | — | Full display name. Example: `"Manchester City"`. |
| `shortName` | string | no | `""` | 2–5 character abbreviation for standings tables. Example: `"MCI"`. |
| `city` | string | yes | — | City the team is based in. |
| `country` | string | yes | — | Football country code. See [Country Codes](#country-codes) below. Example: `"ENG"`. |
| `colors.primary` | string | yes | — | Primary kit color as a hex string. Example: `"#1c6bba"`. |
| `colors.secondary` | string | yes | — | Secondary kit color as a hex string. Example: `"#ffffff"`. |
| `playStyle` | string | no | `"Balanced"` | Team's tactical tendency. One of: `"Balanced"`, `"Attacking"`, `"Defensive"`, `"Possession"`, `"Counter"`, `"HighPress"`. Any other value, including another case such as `"balanced"`, is read as `"Balanced"` with an [`unknownValue` warning](CLI_REFERENCE.md#ofm-cli-validate-path). |
| `stadiumName` | string | no | `""` | Home stadium name. |
| `reputationRange` | [integer, integer] or null | no | `null` | `[min, max]` reputation (0–1000). The game draws a random value in this range at world generation. Higher = more prestigious. It also sets how good the players the game generates for the club are. In a country with several divisions, those squads are drawn further apart than the clubs' reputations alone would put them, towards the spread the whole country has. The gaps are at most doubled in a country with two levels and tripled in one with three, so clubs you give nearly the same reputation still get nearly equal squads. Players you write yourself keep the ratings you give them. |
| `financeRange` | [integer, integer] or null | no | `null` | `[min, max]` budget in euros. The game draws a random value in this range at world generation. A club always starts with enough to pay its wages for `16` weeks, so a low range can end higher. |
| `logo` | string or null | no | `null` | Relative path to the team's logo image inside the package. Example: `"assets/logos/manchester-city.png"`. |
| `kitPattern` | string or null | no | `null` | Jersey pattern used when drawing the club's kit. One of: `"Solid"`, `"Stripes"`, `"Hoops"`, `"HalfAndHalf"`, `"Diagonal"`. Any other value is read as `"Solid"` with an [`unknownValue` warning](CLI_REFERENCE.md#ofm-cli-validate-path). |
| `foundedYear` | integer or null | no | `null` | Year the team was founded. If omitted or `null`, the game draws a random year between 1880 and 1959 at world generation. Example: `2005`. |

**Example:**
```json
{
  "schema": "team",
  "id": "manchester-city",
  "name": "Manchester City",
  "shortName": "MCI",
  "city": "Manchester",
  "country": "ENG",
  "colors": { "primary": "#1c6bba", "secondary": "#ffffff" },
  "playStyle": "HighPress",
  "stadiumName": "Etihad Stadium",
  "reputationRange": [850, 1000],
  "financeRange": [50000000, 200000000],
  "foundedYear": 2005
}
```

---

## `player` — Player Definition

Defines a specific player. Reference teams and countries by their `id`.

Players the game generates leave it when no club wants them: at 21 if nobody promotes them from the
academy, and as free agents after two or three seasons without a club. A player you define never does. At
21 a youth player of yours joins the first team, and a free agent of yours stays available. He still
retires when he is old. There is nothing to set for this.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Stable slug. A missing or empty one is refused with `missingId`. |
| `name` | string | no | `""` | What the player is called. With `firstName`/`lastName` it is the on-pitch and schedule name: `"Pelé"` stays `"Pelé"`, and a name that starts with the first name drops those words (`"Alfredo Di Stefano"` with `firstName: "Alfredo"` is `"Di Stefano"`, `"Nicolás de la Cruz"` is `"de la Cruz"`). The squad and finance tables show the real name, `firstName` + `lastName`. Alone, without `firstName`/`lastName`, it is split at the first space into first and last name. If `name` is omitted or empty, the on-pitch name falls back to `lastName`, then the full name. |
| `firstName` | string | no | `""` | First name. Used for display and name pool lookup. |
| `lastName` | string | no | `""` | Last name. |
| `club` | string | no | `""` | Team `id` this player starts at. Must match an existing team. |
| `nationality` | string | no | `""` | Country `id` (ISO alpha-2 or football code). Example: `"ENG"`, `"ES"`. |
| `position` | string | no | `"Goalkeeper"` | Player position. See [Position Values](#position-values). |
| `footedness` | string or null | no | Depends on position | Preferred foot, for any position. One of: `"Left"`, `"Right"`, `"Both"`. Any other value is read as `"Right"` with an [`unknownValue` warning](CLI_REFERENCE.md#ofm-cli-validate-path). See [Identity fields](#identity-fields) for a player without one. |
| `dateOfBirth` | string or null | no | `null` | ISO 8601 date: `"YYYY-MM-DD"`. Example: `"1990-05-15"`. |
| `age` | integer or null | no | `null` | Player age at world generation start. Used if `dateOfBirth` is absent. |
| `youth` | boolean | no | `false` | If `true`, the player joins the club's youth/academy squad instead of the first team. |
| `photo` | string or null | no | `null` | Relative path to a player photo asset bundled in the package. |
| `overall` | integer (1–99) or null | no | `null` | Overall ability rating. The engine generates a realistic attribute spread from this value. |
| `potential` | integer (1–99) or null | no | `null` | Career ceiling. Omit it and the engine rolls one from the player's ability and age. See below. |
| `attributes` | object or null | no | `null` | Explicit attribute block. Replaces `overall`-based generation entirely — this is not a partial override, so any of the 19 attributes you omit takes its default (8 are optional; the other 11 are required). See [Attributes](#attributes). |
| `contractStart` | string or null | no | `null` | ISO date (`"YYYY-MM-DD"`) the current contract began. Omit it and the start is given when a career opens. See [Contracts](#contracts). |
| `contractEnd` | string or null | no | `null` | ISO date the contract ends. Give this **or** `contractLength`, not both. |
| `contractLength` | integer (1–5) or null | no | `null` | Contract length in years, as an alternative to `contractEnd`; ends on 30 June. |
| `wage` | integer or null | no | `null` | **Weekly** wage in the game's money. Omit it and it is sized from the player's value. |
| `value` | integer (0–9007199254740991) or null | no | `null` | Market value in the game's money on the day a career opens. It then follows the player; see below. Omit it and it is sized from ability and age. |
| `weakFoot` | integer (1–5) or null | no | `null` | Weak-foot skill. Only kept for a specific `position`; see [Identity fields](#identity-fields). |
| `alternatePositions` | array of positions | no | `[]` | Other positions the player can cover. Same restriction as `weakFoot`. |
| `condition` | integer (0–100) or null | no | `null` | Match sharpness. Omit it and it is rolled in a realistic band. |
| `morale` | integer (0–100) or null | no | `null` | Morale. Omit it and it is rolled in a realistic band. |
| `careerHistory` | array of career entries | no | `[]` | Earlier clubs. See [Career history](#careerhistory--career-history). |

### `attributes`

Each is an integer from 1 to 99.

| Attributes | Required |
|------------|----------|
| `pace`, `stamina`, `strength`, `passing`, `shooting`, `tackling`, `dribbling`, `defending`, `positioning`, `vision`, `decisions` | yes |
| `agility`, `composure`, `aggression`, `teamwork`, `leadership`, `handling`, `reflexes`, `aerial` | no, `50` when left out |

> **Tip**: You only need to specify `overall` *or* `attributes` — not both. For most authored players, `overall` is sufficient. Use `attributes` for precise control.

### Contracts

A contract runs from a start to an end, and you can write either or both ends of it.

- **`contractEnd`** is an absolute date. It is exactly right for the period you wrote the package
  for, and nonsense outside it: a squad built for 2010 and played in 2026 has every contract long
  expired. Use it when you want that.
- **`contractLength`** is a number of years, 1 to 5 (the same ceiling negotiation uses). It is
  counted from the year of `contractStart` when you give one, and otherwise from the year the career opens in,
  ending on 30 June like every generated contract. So the same package works whichever year a player
  starts in. Use this for a package meant to be played in any era.
- Give **one or the other**. Writing both is an error, because they say the same thing two ways.
- **`contractStart` alone** is half an interval. Your start is kept, and the game rolls how long the
  player has left: counted from the year the career opens in, or from your start if it is later.
- **Leave all three out** and the game rolls a contract that starts with the career.

A rolled length depends on the player's age in the opening year, the same for your players as for
the ones the game makes up: 3 to 5 years up to 21, 2 to 4 up to 27, 2 or 3 up to 31, and 1 or 2 from
32 on.

**When the start is not written.** It is given when a career opens, from the club's own season
rather than a fixed date, because a club's season does not begin on the same day everywhere: a
Brazilian club's opens in December of the year before. It is never later than the day the career
begins, and it is left unknown rather than invented if it would not come before the end. A start
you *do* write is kept exactly as you wrote it, even one after the career begins, for a deal that
has not started yet.

`wage` is **weekly**, matching how the game stores and pays it. `value` and `wage` are whole numbers
and may be `0`; a `0` is used as written and is not treated as "omitted".

A `value` is the price the career opens with, not one that stays. The game updates every player's
market value at each season's end, on 1 January and on 1 July, from his rating and his age. A value
you wrote keeps its proportion: a player you priced at twenty times what the game would is always
priced at twenty times what the game would, so he costs more as he improves and less as he ages. A
`value` of `0` stays `0`. What a player asks to be paid is worked out from his rating and age, not
from his `value`. If you leave out his `wage`, though, his opening wage is sized from the `value`, and
he never asks for less than 75% of the wage he is on when he renews.

### Identity fields

The player keeps the `footedness` you write, even if the game picks a more specific position.
For example, a `Defender` with `"footedness": "Right"` can become a right-footed left-back.
If you leave it out, the game uses the keeper's id for a `Goalkeeper`, the player's side or id
for a `Defender`, `Midfielder` or `Forward`, and `"Right"` for a specific outfield position.

To set `weakFoot` or `alternatePositions`, choose a **specific outfield position** such as
`CentralMidfielder` or `Striker`. A written `weakFoot` takes priority. If you write `"Both"`
and leave out `weakFoot`, the player gets 5. Each alternate must be a different specific
outfield position and may appear only once.

### `careerHistory` — career history

`careerHistory` records the clubs a player has already played for. Each entry is:

| Field | Type | Description |
|-------|------|-------------|
| `season` | integer (1–9999) | The calendar year the season began in. |
| `teamName` | string | The club's name as the profile should read. **Required**, free text. |
| `teamId` | string or null | A team ID in this package or, for a patch, in its base. Omit it for a club outside the world. |
| `appearances`, `goals`, `assists` | integer | Counts for that spell. Default `0`. |

A club does not have to be in your package: give its `teamName` and leave `teamId` out. A package
that contains only Real Madrid can still record Zidane's years at Juventus. Two entries may
share a season, for a player who moved clubs mid-year.

A new world gives its players past seasons it makes up. A player with a `careerHistory` gets none of
them, and no award of those seasons: his career opens with exactly the entries you wrote.

### `potential` — the career ceiling

`potential` is how good a player can *become*, and it is independent of how you expressed how good
they are *now* — set it alongside either `overall` or `attributes`.

Leave it out and nothing changes: the engine rolls a ceiling from the player's ability and age,
exactly as it did before the field existed, so every package written without it generates the same
players it always did. Set it and the number is yours; the engine will not overwrite it.

Three things to know before using it.

- **It cannot sit below current ability**, and validation will tell you if it does. Which ability it
  is measured against follows the same precedence generation uses: your `attributes` block if you
  wrote one, otherwise your `overall`, otherwise the default ability a player with neither is
  generated at.
- **A player who has reached their ceiling stops improving.** Training raises attributes only while
  there is headroom left, so a player generated at their ceiling never develops again. That is a
  reasonable thing to author for a finished veteran — just not what you want for a 19-year-old.
  Writing `overall` and `potential` equal is the way to say "this player is finished", and it does
  exactly that: the engine bounds the attribute spread it generates so a player is never created
  above their own ceiling.
- **Wonderkid is a trait.** The [rating rule](../../src-tauri/crates/ofm_core/src/player_rating.rs)
  requires a player aged 20 or younger with [S-tier potential](../../src-tauri/crates/ofm_core/src/player_tier.rs)
  at least 14 points above their current overall rating. The game calculates that rating
  from the player's attributes and natural position. You cannot set the trait directly.

  The profile badge shows your club's opinion. The same rule uses the rating the club knows
  and the midpoint of its estimated potential range, rounded down. A player can earn the
  trait and still have no badge, or the reverse. Without an opinion, the club shows no badge.

### Position Values

| Value | Role |
|-------|------|
| `"Goalkeeper"` | Goalkeeper |
| `"CenterBack"` | Centre-back |
| `"LeftBack"` | Left back |
| `"RightBack"` | Right back |
| `"LeftWingBack"` | Left wing-back |
| `"RightWingBack"` | Right wing-back |
| `"DefensiveMidfielder"` | Defensive midfielder |
| `"CentralMidfielder"` | Central midfielder |
| `"AttackingMidfielder"` | Attacking midfielder |
| `"LeftMidfielder"` | Left midfielder |
| `"RightMidfielder"` | Right midfielder |
| `"LeftWinger"` | Left winger |
| `"RightWinger"` | Right winger |
| `"Striker"` | Striker |
| `"Defender"` | Generic defender (engine assigns specific role) |
| `"Midfielder"` | Generic midfielder |
| `"Forward"` | Generic forward |

**Example:**
```json
{
  "schema": "player",
  "id": "john-smith",
  "firstName": "John",
  "lastName": "Smith",
  "club": "northshire-fc",
  "nationality": "ENG",
  "position": "CentralMidfielder",
  "dateOfBirth": "1998-03-22",
  "overall": 72
}
```

---

## `staff` — Coaching & Backroom Staff

Defines a non-playing staff member (manager assistant, coach, scout, or physio). Place these inside `staff/*.json` in the `"items"` array. Reference teams by their `id`.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Stable slug. A missing or empty one is refused with `missingId`. |
| `firstName` | string | no | `""` | First name. |
| `lastName` | string | no | `""` | Last name. |
| `club` | string | no | `""` | Team `id` this staff member belongs to. Empty = unattached / free agent. |
| `nationality` | string | no | `""` | Country `id` (ISO alpha-2 or football code). |
| `role` | string | no | `"Coach"` | One of: `"AssistantManager"`, `"Coach"`, `"Scout"`, `"Physio"`. |
| `specialization` | string or null | no | `null` | Coaching focus (coaches only). One of: `"Fitness"`, `"Technique"`, `"Tactics"`, `"Defending"`, `"Attacking"`, `"GoalKeeping"`, `"Youth"`. |
| `dateOfBirth` | string or null | no | `null` | ISO 8601 date: `"YYYY-MM-DD"`. |
| `age` | integer or null | no | `null` | Age at world generation start. Used if `dateOfBirth` is absent. |
| `knownAs` | string or null | no | `null` | What they are called when it differs from their name, for example `"Cafu"` for Marcos Evangelista. `firstName` and `lastName` stay the real name; the game shows `knownAs` wherever a staff name is drawn. |
| `attributes` | object or null | no | `null` | Explicit attribute overrides. |
| `attributes.coaching`, `attributes.judgingAbility`, `attributes.judgingPotential`, `attributes.physiotherapy` | integer (1–99) | with `attributes` | — | Coaching, judging a player's ability and their potential, and physiotherapy. |

**Example:**
```json
{
  "schema": "staff",
  "id": "alex-ferguson",
  "firstName": "Alex",
  "lastName": "Ferguson",
  "club": "northshire-fc",
  "nationality": "ENG",
  "role": "AssistantManager",
  "specialization": null,
  "dateOfBirth": "1941-12-31"
}
```

### Managers, and why you cannot author one yet

There is no `manager` schema, and **an assistant manager is not a way to author one**. A staff
member you write with `role: "AssistantManager"` is exactly that: the club's assistant manager.
The Ferguson example above authors an assistant, nothing more.

Every club that has no manager of its own is given a newly invented one when the world is built.
That manager is a separate person from anyone on the club's staff, with their own name, their own
nationality and their own reputation — a manager's standing is never taken from the club they
happen to work for.

Your authored staff are left exactly as you wrote them. Nothing is promoted out of the staff list,
renamed, or replaced.

An earlier version of the game did build a club's manager by copying its assistant manager's
details. If you have a package that relied on that to name a club's manager, it no longer will —
the person you wrote stays an assistant, and the club gets a manager of its own. Authoring
managers directly is planned; until then, a club's manager is not yours to set.

**The one exception is mid-career.** If an AI club is left without a manager — its manager sacked,
say — its assistant manager steps up to cover the post, and keeps their own job while doing it.
That is a stand-in, not a rewrite: the same person holds both roles for as long as the club is
without a permanent manager, and their staff record is untouched throughout.

The assistant and nobody else. A club with staff but no assistant manager appoints a new person
instead; a coach, a scout or a physio is never moved sideways into the dugout.

The club *you* take over is never affected. Taking charge dismisses the incumbent to make room for
you, so there is no vacancy for anyone to step into.

---

## `confederation` — Region Definition

Defines a football confederation or regional grouping. You only need this if you are creating fictional confederations not in the built-in catalog.

**Built-in confederation ids:** `europe`, `south-america`, `north-america`, `central-america`, `africa`, `asia`, `oceania`

These are the game's regional groupings, which split the Americas into three. They are not the six FIFA confederations — `uefa`, `concacaf` and the rest are not ids you can reference, and a package that wants them has to define them itself.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Stable slug. Example: `"europa-fictiva"`. |
| `name` | string | yes | — | Display name. Example: `"Europa Fictiva"`. |

**Example:**
```json
{ "schema": "confederation", "id": "fictland-union", "name": "Fictland Football Union" }
```

---

## `country` — Country Definition

Defines a country. You only need this for fictional countries. Standard football country codes (`ENG`, `ES`, `DE`, `FR`, `IT`, `PT`, `BR`, `AR`, etc.) are built-in and do not need to be re-declared.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `id` | string | yes | — | Country code or slug. Used in `team.country`, `player.nationality`, and competition country references. |
| `name` | string | yes | — | Display name. Example: `"England"`. |
| `confederation` | string | no | `""` | Confederation `id` this country belongs to. Must match a built-in or package-defined confederation. |

**Example (fictional country):**
```json
{ "schema": "country", "id": "NOR", "name": "Northshire Republic", "confederation": "europe" }
```

---

## Country Codes

The following codes are in the built-in catalog and can be used in `team.country` and `player.nationality` without defining a `country` entity:

| Code | Country | Code | Country | Code | Country |
|------|---------|------|---------|------|---------|
| `ENG` | England | `SCO` | Scotland | `WAL` | Wales |
| `NIR` | Northern Ireland | `ES` | Spain | `DE` | Germany |
| `FR` | France | `IT` | Italy | `PT` | Portugal |
| `NL` | Netherlands | `BE` | Belgium | `BR` | Brazil |
| `AR` | Argentina | `CO` | Colombia | `MX` | Mexico |
| `US` | United States | `CN` | China | `JP` | Japan |
| `KR` | South Korea | `SA` | Saudi Arabia | `NG` | Nigeria |
| `SN` | Senegal | `GH` | Ghana | `EG` | Egypt |
| `MA` | Morocco | `ZA` | South Africa | `AU` | Australia |

This is not the complete list. The full list is in [`nations.rs`](../../src-tauri/crates/ofm_core/src/nations.rs) in the source.

---

## `competition` — Competition Definition

Competitions are the most complex entity. A competition defines a league, cup, or continental tournament and the rules for selecting participants.

### Required Fields

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | Stable slug. Example: `"eng-premier-league"`. Must be unique. |
| `name` | string | Display name. Example: `"Premier League"`. |
| `type` | string | Competition category. See [Competition Types](#competition-types). |
| `scope` | string | Geographic scope. See [Competition Scopes](#competition-scopes). |
| `format` | object | Format rules. See [Format](#format). |
| `participants` | object | How participants are chosen. See [Participants](#participants). |

### Optional Fields

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `countryId` | string or null | `null` | Country this competition belongs to. Set it for `Domestic` scope: a league without one takes no part in the promotion and relegation that `priority` sets up. Only a `calendar.division` is refused without it. |
| `regionId` | string or null | `null` | Region this competition belongs to. Set it for `Regional` and `Continental` scope. It loads without one, but then choosing that region to follow does not choose the competition. |
| `requiredRegionIds` | array of strings | `[]` | Ids of regions this competition draws on. Each must exist. They do not decide whether the competition is created or played. Only its clubs do: one left with fewer than two is skipped. A manager can follow it only with all of these regions followed too; managing one of its clubs follows them. For a `ContinentalClub` competition that no [berth](#berths) leads into, they are also the regions whose first divisions and domestic cups fill its places each season. A league or cup counts only when its own `regionId` is one of them. An empty list means every region that some competition has as its `regionId`. Places still free go to the clubs with the highest reputation in those regions. |
| `priority` | integer | `0` | Tier rank within a country: **lower is the higher division**. Domestic `League` competitions in `LeagueTable` format that share a `countryId` form a promotion/relegation pyramid ordered by it, so a first division is `0` and a second `1`. Gaps are fine. Priorities must be unique within a country except for domestic `positionRange` targets and groups of feeders sharing such a target. A tier tied with a berth target or a sibling feeder also skips automatic swaps. When two divisions share a priority, their `positionRange` berths decide which is higher: a division that sends its first place to another sits below it, and one that sends its last place without its first sits above it. A lone berth for middle places goes up. When the berths don't settle it, the competition whose id sorts first is higher. Also ranks continental cups by prestige, lowest first. |
| `berths` | array | `[]` | Qualification spots this competition awards to other competitions. See [Berths](#berths). |
| `seasonStartMonth` | integer (1–12) | `8` | Month the season begins. |
| `seasonStartDay` | integer (1–31) | `1` | Day of the month the season begins. |
| `calendar` | object or null | `null` in scaffolds | The tier of the division and, in a split season, which half this is. The game shows both with the league. It changes match dates only in Argentina (`AR`) and Colombia (`CO`), and only for a table of one leg: a club at home to another in the opening half is away to it in the closing half, and an opening half that starts on 1 February plays more often than once a week when it needs to in order to end by `windowEnd`, or before the finals in a World Cup year. Its rounds are never less than three days apart, so a half with too many of them still ends later. Every other table plays one round a week whatever this says. Scaffolds leave grouping undeclared so format, scope and country can be changed in the Package Editor, which has no calendar control. Use the annotated `ofm-cli schema competition` shape to opt in. |
| `calendar.division.familyId` | string | absent | Non-blank stable family shared by related tiers/phases. A division declaration requires a domestic league-table format and `countryId`. |
| `calendar.division.tier` | positive integer | absent | Explicit tier within that family. Names and participant overlap never supply this identity. |
| `calendar.division.phase` | enum | `"annual"` | `"annual"`, `"opening"` or `"closing"`. Opening/closing declarations require `windowEnd`. |
| `calendar.windowEnd` | object | absent | Optional valid `{ "month": 6, "day": 30 }` end date. An end before the opener belongs to the following year. |
| `calendar.windowEnd.month`, `calendar.windowEnd.day` | integer | absent | The end date's month (1–12) and day of the month. |
| `nameKey` | string or null | `null` | i18n key for a translated competition name. |
| `logo` | string or null | `null` | Relative path to the competition's badge image inside the package. |

### Competition Types

| Value | Use |
|-------|-----|
| `"League"` | Domestic league table |
| `"Cup"` | Domestic knockout cup |
| `"ContinentalClub"` | Club-level continental tournament (e.g. Champions League) |
| `"InternationalClub"` | Club-level international tournament |
| `"InternationalNation"` | National team tournament |
| `"FriendlyCup"` | Pre-season or friendly tournament |

### Competition Scopes

| Value | Use |
|-------|-----|
| `"Domestic"` | Belongs to one country; set `countryId` |
| `"Regional"` | Belongs to a region; set `regionId` |
| `"Continental"` | Continent-wide; set `regionId` |
| `"International"` | Global tournament |

### `format`

```json
"format": {
  "kind": "LeagueTable",
  "legs": 2
}
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `kind` | string | — | One of: `"LeagueTable"`, `"Knockout"`, `"GroupAndKnockout"`. |
| `legs` | integer | `2` | _(LeagueTable / groups phase only)_ How many times each pair of clubs meets. `1` = once, `2` = home and away. Three or more are allowed while the league fits in a year; see below. |
| `groupSize` | integer | `4` | _(GroupAndKnockout only)_ Maximum clubs per group. Uneven fields are balanced across groups. |
| `qualifiersPerGroup` | integer | `2` | _(GroupAndKnockout only)_ Clubs advancing from each group. |
| `bestThirdQualifiers` | integer | `0` | _(GroupAndKnockout only)_ How many of the best clubs placed just below the automatic places also advance. With `qualifiersPerGroup` `2` they are the best third-placed clubs, like in the 2026 World Cup; with `1`, the best runners-up. |

A `LeagueTable` must finish before its next season starts. It plays one round a week, so it has room for 53 rounds; the opening half of a split season can play more often (see `calendar`), down to a round every three days, and has room for 122. One leg takes one round fewer than the number of clubs, or as many rounds as clubs when that number is odd. Validation refuses a longer league and names the most legs it can have. For a selector it counts the clubs the selector finds; in a patch, whose base can change them, it does so only with the base (`ofm-cli validate <patch> --base <base>`) and when a career starts.

| Clubs | Most `legs` |
|-------|-------------|
| 4 | 17 |
| 10 | 5 |
| 18 | 3 |
| 20 | 2 |
| 27 | 1 |
| 54 | 1 |

At one round a week, more than 54 clubs do not fit in one league table, whatever its `legs`.

### `participants`

Exactly one of `explicit` or `selector` must be set.

| Field | Type | Description |
|-------|------|-------------|
| `explicit` | array of strings | The team ids that take part. |
| `selector` | object | A rule that picks the teams. |
| `selector.kind` | string | Which rule; see the table of selector kinds below. |
| `selector.country` | string | Country id the clubs come from. |
| `selector.region` | string | Region id the clubs come from. |
| `selector.count` | integer | How many teams to take. |
| `selector.sourceCompetition` | string | Competition id whose top finishers take part. |
| `selector.excludeCompetitions` | array of strings | Competition ids whose participants are left out (e.g. to fill a second division without repeating first division clubs). |

**Explicit list:**
```json
"participants": {
  "explicit": ["team-id-1", "team-id-2", "team-id-3", "team-id-4"]
}
```
List at least two teams. A patch can name clubs from its base. Check those IDs
with [`validate --base`](INSTALLING_PACKAGES.md#multiple-packages-and-merging).

**Selector:**
```json
"participants": {
  "selector": {
    "kind": "topByReputation",
    "country": "ENG",
    "count": 20
  }
}
```

| Selector Kind | Description | Fields it uses |
|---------------|-------------|----------------|
| `"topByReputation"` | Top N clubs by reputation in a country | `country`, `count` (≥ 2), optionally `excludeCompetitions` |
| `"allInCountry"` | All clubs from a country | `country`, optionally `excludeCompetitions` |
| `"allInRegion"` | All clubs from a region | `region`, optionally `excludeCompetitions` |
| `"championsOf"` | Top N finishers of another competition, or all its clubs without a `count` | `sourceCompetition`, optionally `count` |

A kind picks the same clubs whatever the other fields say. Validation warns about each one that is filled in, with `selectorFieldIgnored`.

### `berths`

Berths define automatic qualification spots that a competition awards to other competitions. For example, a league's top two finishers qualify for a continental cup.

| Field | Type | Description |
|-------|------|-------------|
| `target` | string | Competition id the place is in. |
| `rule` | object | Who earns the place. |
| `rule.kind` | string | `"positionRange"`, `"cupWinner"` or `"playoffWinner"`; see the table of rule kinds below. |
| `rule.from`, `rule.to` | integer | First and last league position (1-based, inclusive). Not for `"cupWinner"`. |
| `fallbackTo` | string or null | Competition id that takes a club its `target` cannot. |

When the target is a domestic `LeagueTable`, a primary `positionRange` berth also drives promotion: those place-getters replace the target's bottom finishers (the league keeps its authored size) and the dropouts return to the feeders quota-first — each feeder receives as many dropouts as it promoted, which accounts for all of them. A club only moves while it is still registered with the competition it is leaving, so a club the ordinary ladder has already moved is never promoted a second time.

The target is left out of the linear adjacent-tier swap so sibling regional groups do not promote into each other. When two or more leagues send `positionRange` berths to the same target they are treated as one sibling group and **all** of them leave the ladder — otherwise which group swapped with the tier below would depend on the order the competitions happen to be declared in. A tier below such a group therefore has no automatic promotion path: give it `positionRange` berths into the groups if its clubs should be able to go up. A league that is the *sole* `positionRange` feeder into a target keeps its ordinary ladder edge, so a plain two-tier pyramid can be written as data without losing promotion and relegation with the tier beneath it.

`CupWinner`, `PlayoffWinner`, and `fallbackTo` targets do not take a league out of that ladder. `fallbackTo` is a continental cascade only — it never awards a domestic promotion place, because a club that misses its primary target simply stays in its own league.

Receiving tables in the same country with the same clubs count as one division, even when two berths name different halves. Each named table supplies its own bottom finishers. For unrelated destinations, a club qualifying for both takes the higher-ranked offer and keeps its registration in the other feeder.

Leagues sending clubs to the same domestic division must have exactly the same clubs or no club in common after selectors resolve. For a split season, both halves' declared places count. A club qualifying twice goes up once, and the runner-up gets no extra place. Both halves lose the promoted clubs and receive the same replacements, even if only one half awards places.

A `positionRange` berth from one half to the other still lets the target share the source's priority. It moves no clubs and does not rank one half above the other. Sharing clubs alone gives no priority exemption. In a country with repeated league registrations, only declared berths move clubs between divisions. This applies even to lower divisions with separate club lists.

In an existing career, the game skips the exchange at every rollover while feeder rosters partially overlap. This includes halves that have already drifted apart. The game leaves their rosters intact and logs the leagues and the reason each time. It also skips the exchange whenever a returning club is already registered in a feeder.

When berths award more places in a continental cup than the cup has, each region that awards them gets an even share of the field. A share goes by finish: first places, then second places, and so on. The winner of a cup counts as second. Only the finish counts and not the division, so the winner of a second division with a berth ranks with the other champions. Reputation decides between clubs with the same finish. Places that do not divide evenly, or that a region cannot fill, go to the best finishers left. A competition's region is its `regionId`, or its country's region if it has none. A competition with neither gets no share of its own, and the clubs it sends count for the region of their own country. When the berths award too few places, the clubs of highest reputation in the cup's regions fill the field.

Regional groups feeding one Central League:

```json
"berths": [
  {
    "target": "central-league",
    "rule": { "kind": "positionRange", "from": 1, "to": 2 }
  }
]
```

A league awarding several berths at once — a continental place and a relegation play-off place:

```json
"berths": [
  {
    "target": "continental-cup",
    "rule": { "kind": "positionRange", "from": 1, "to": 2 }
  },
  {
    "target": "relegation-play-off",
    "rule": { "kind": "positionRange", "from": 17, "to": 20 }
  }
]
```

| Berth Rule Kind | Description |
|-----------------|-------------|
| `"positionRange"` | League finishers from position `from` to `to` (1-based, inclusive) |
| `"cupWinner"` | The winner of this cup |
| `"playoffWinner"` | The winner of a playoff contested by league finishers in `[from, to]` (1-based, inclusive) |

### Full Example

A domestic league using `topByReputation` selector, whose first eight go to the cup below:

```json
{
  "schema": "competition",
  "id": "eng-premier-league",
  "name": "Premier League",
  "type": "League",
  "scope": "Domestic",
  "countryId": "ENG",
  "priority": 0,
  "format": {
    "kind": "LeagueTable",
    "legs": 2
  },
  "participants": {
    "selector": {
      "kind": "topByReputation",
      "country": "ENG",
      "count": 20
    }
  },
  "berths": [
    { "target": "continental-champions-cup", "rule": { "kind": "positionRange", "from": 1, "to": 8 } }
  ],
  "seasonStartMonth": 8,
  "seasonStartDay": 1
}
```

A group + knockout continental tournament. The selector fills its first season with the eight strongest clubs of the league, and the league's berths fill the later ones. A competition left with fewer than two clubs is not created, so a selector that takes only one champion never makes a cup:

```json
{
  "schema": "competition",
  "id": "continental-champions-cup",
  "name": "Continental Champions Cup",
  "type": "ContinentalClub",
  "scope": "Continental",
  "regionId": "europe",
  "priority": 100,
  "format": {
    "kind": "GroupAndKnockout",
    "legs": 1,
    "groupSize": 4,
    "qualifiersPerGroup": 2
  },
  "participants": {
    "selector": {
      "kind": "championsOf",
      "sourceCompetition": "eng-premier-league",
      "count": 8
    }
  }
}
```

---

## `names` — Name Pools

Provides first and last name lists for random player name generation. Keyed by the code players carry as their `nationality`: the [country codes](#country-codes) above, such as `BR` for Brazil and `ENG` for England, or the `id` of a country your package defines. A pool under any other code, such as `BRA`, is not used for that country's players.

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `version` | unsigned integer | no | `0` | Name pool version. New projects write `1`. This field is independent of the package format. Merging keeps the highest pool version. |
| `description` | string | no | `""` | Optional description of the name pool. |
| `pools` | object | yes | — | Map of country code → name lists. |
| `pools.<code>.first_names` | array of strings | yes | — | First name list for this country. |
| `pools.<code>.last_names` | array of strings | yes | — | Last name list for this country. |

> **Note:** The name pool fields use **snake_case** (`first_names`, `last_names`), unlike most other entities which use camelCase. This matches the internal serialization format.

**Example:**
```json
{
  "schema": "names",
  "version": 1,
  "description": "Fictional name pools for Northshire",
  "pools": {
    "NOR": {
      "first_names": ["Aldo", "Bram", "Celia", "Dana"],
      "last_names": ["Northwick", "Ashfield", "Moorgate"]
    }
  }
}
```

The built-in name pools already cover common footballing countries. You only need to define name pools for countries your package introduces, or if you want to customize the names generated for existing countries.
