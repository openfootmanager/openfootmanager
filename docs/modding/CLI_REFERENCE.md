# ofm-cli Reference

`ofm-cli` is a standalone command-line tool for creating, editing, validating, and packaging `.ofm` content. It is built from the same `ofm_core` library that the game itself uses, so validation results are authoritative.

---

## Installation

Run these commands from the repository root with the
[pinned Rust toolchain](../../rust-toolchain.toml). To build a local copy, run

```bash
cargo build --locked --manifest-path src-tauri/Cargo.toml -p ofm-cli --release
```

By default the binary is `src-tauri/target/release/ofm-cli` (`ofm-cli.exe` on Windows).
Add that directory to your `PATH` or use the full path in the examples.

To install the command directly instead, run

```bash
cargo install --locked --path src-tauri/crates/ofm-cli
```

Or download a pre-built binary from the [Releases](https://github.com/sturdy-robot/openfootmanager/releases) page.

---

## Commands

### `ofm-cli new <name>`

Scaffold a new package directory with stub files and a manifest.

Like the World Editor, `new` sets `license` to `CC0-1.0`, `gameMinVersion` to `0.3.0` and `baseYear` to the current calendar year. Change these in `package.json` before distributing the package if needed.

```bash
ofm-cli new my-league
ofm-cli new "東京" --id tokyo
ofm-cli new my-league --author "Your Name" --version 1.0.0 --type database --dir ./output/my-league
```

**Arguments:**

| Argument | Description |
|----------|-------------|
| `name` | Package name (used as default directory name and `name` field in the manifest) |

**Flags:**

| Flag | Default | Description |
|------|---------|-------------|
| `--dir <path>` | `./<name>` | Where to create the package directory |
| `--id <id>` | Derived from the name | Set the install key without changing the display name. |
| `--author <string>` | _(empty)_ | Author name, written to manifest |
| `--version <string>` | `1.0.0` | Semantic version string |
| `--type <type>` | `database` | Package type: `database`, `patch`, or `assets` |

The generated ID keeps Latin letters (A–Z) and digits. If the name produces no ID or a reserved one such as `con`, use a different name or pass `--id` as in the Tokyo example. The same package ID checks apply to both.

**Creates:**

```
<name>/
  package.json
  teams/teams.json
  players/players.json
  staff/staff.json
  confederations/confederations.json
  countries/countries.json
  competitions/competitions.json
  names/names.json
```

Each stub file has `{ "schema": "<entity>", "items": [] }` and is ready to receive entries.

---

### `ofm-cli schema <entity>`

Print an annotated JSON template for an entity type. Use this to learn the fields and constraints before writing your own files.

```bash
ofm-cli schema team
ofm-cli schema competition
ofm-cli schema world
```

**Valid entity names:** `world`, `team`, `player`, `staff`, `confederation`, `country`, `competition`, `names`

The output is a JSONC-style template (with `//` comments) — not valid JSON, but meant for reading. Copy-paste the fields you need into your own files.

---

### `ofm-cli add <entity> [name]`

Scaffold a single entity file inside an existing package directory.

```bash
# Create a new file with one entry
ofm-cli add team "FC Lisbon" --dir my-league

# Append to an existing file
ofm-cli add team "SL Benfica" --dir my-league --append-to fc-lisbon.json

# Output YAML instead of JSON
ofm-cli add player "Luis Figo" --dir my-league --format yaml
```

**Arguments:**

| Argument | Description |
|----------|-------------|
| `entity` | Entity type: `team`, `player`, `staff`, `confederation`, `country`, `competition`, `names` |
| `name` | (optional) Display name — pre-fills the `name` field and generates a slug for `id` |

**Flags:**

| Flag | Default | Description |
|------|---------|-------------|
| `--dir <path>` | `.` (current directory) | Package directory |
| `--append-to <file>` | _(create new file)_ | Append the entry to an existing file in the entity subdirectory instead of creating a new file |
| `--format <fmt>` | `json` | Format for new files, either `json` or `yaml` |

**Notes:**
- Without `--append-to`, a new file is created in the entity's subdirectory named after the slug (e.g. `teams/fc-lisbon.json`)
- Use a filename such as `--append-to squad.yaml` for a file in the entity's subdirectory. If the file's `schema` is missing or names a different kind, the command leaves the file unchanged.
- The command keeps the file's JSON or YAML format and key order. It rewrites spacing and drops YAML comments.
- If the file holds one entity, its fields move into the first entry of `items` and the new entry comes second. The file keeps `schema` at the top. If `items` already exists, the new entry goes at the end.
- A `names` file keeps its own `pools` at the top. The loader reads those pools after the entries in `items`, so the top-level pool wins if both give names for the same country.
- `world` is not a valid entity type for `add` — use `new` to create or edit `package.json` directly
- All fields default to documented placeholder values; edit the file afterward

---

### `ofm-cli validate <path>`

Validate a package directory or a `.ofm` archive. Reports all errors with file location and i18n code.

A **patch** package (`packageType: "patch"`) names clubs that its base database defines, so alone it cannot be told apart from a package with a typo: its club references are not errors, and validation prints a warning that they were not checked. Give it its base to check them as the game does when it starts a career on the stack: `ofm-cli validate my-patch --base my-league` (repeat `--base` for several; each is a directory or a `.ofm`). A club that no package in the stack defines is then reported as `unknownTeam`, the same finding the game gives.

When two leagues share a priority and send clubs to different halves of one division, the patch can list the clubs in either order. If a selector needs the base to identify the halves, use `validate --base` to check the tie. The merged club lists also decide which warnings you see.

The editor and `validate` also warn about blank club names, cities or countries,
club colours outside `#RRGGBB`, and player overall or player and staff attributes
outside 1–99. These warnings do not prevent packing. Missing required fields,
invalid potential and out-of-range reputation remain errors.

The `blockedReturn` warning names a club registered in both a feeder and its domestic target. The package can load. If the final standings would send that club back to any feeder in the group, no club goes up or down between these leagues that season.

The `sharedClub` warning names a club and two leagues that offer it places in different divisions. If it qualifies through both, it takes the higher offer and stays registered in the other league. The editor and CLI both accept the package.

Warnings appear after the result and never change the exit code. For a directory
package, `be.warning.package.unusedAsset` names each unreferenced file under
`assets/` in its `asset` parameter. The scan skips package data files
(`.json`, `.yaml`, `.yml`). If part of the folder cannot be read,
`be.warning.package.assetScanIncomplete` appears alongside any findings.
The scan skips `.ofm` archives and merged stacks. If a base cannot be read and
the merge never runs, the scan still checks the directory you asked to validate.

Club logos, player photos, competition logos and the package logo count as
references. Rooted paths and paths containing `..` components or backslashes
do not count. The scan strips the package ID prefix and ignores repeated
slashes and `.` components. An exact spelling wins. A different case counts
only if the disk finds the reference and the scan found no exact match.
For example, if both `assets/logo.png` and `assets/Logo.png` ship and only
the first is named, the second gets a warning. A link also ships under its
own name, so using its target alone leaves the link unused.

The game ignores unrecognized fields. They produce warnings and the package still loads, validates and packs. Each warning names the file, the field, how many entries carry it and, for a likely typo, the suggested spelling. A dot separates nested fields. A literal dot in a key appears as `\.`.

The `unknownValue` warning names a club's `playStyle` or `kitPattern`, or a player's `footedness`, whose text is not one the game accepts. The spelling must match exactly, so `"balanced"` and `""` are reported too. The warning gives the value written, the one the game uses instead and every accepted value. A field left out gets no warning. When more than ten entries of a file carry the same value, `unknownValueGroup` gives their number instead of naming each. A `packageType` outside `database`, `patch` and `assets` gets `unknownPackageType`. None of these stops the package from loading or packing.

The `selectorFieldIgnored` warning names a field of a competition's `selector` that its `kind` does not use, such as `count` with `allInCountry`. The clubs are picked as if it were not there. The [table of selector kinds](SCHEMA_REFERENCE.md#participants) lists the fields each kind uses.

In a bulk file, `fieldOutsideItems` reports an ignored key beside `items` separately, without counting it as an entry. Move a misplaced field into the entry it belongs to. A names file can still supply top-level `pools` alongside `items`.

```bash
ofm-cli validate my-league
ofm-cli validate my-league.ofm
```

**Arguments:**

| Argument | Description |
|----------|-------------|
| `path` | Directory or `.ofm` file to validate |
| `--base <path>` | A package the one being validated is stacked on (directory or `.ofm`); repeatable. Checks a patch's club references with it |

**Exit codes:** `0` = valid, `1` = one or more errors

**Output examples:**

```
✓ Valid — 18 teams, 360 players, 2 competitions, 1 countries, 0 confederations
```

```
✗ 3 error(s):
  teams/bundesliga.json  be.error.package.unknownCountry (entity=fc-koeln, country=DEU)
  competitions/cups.json be.error.competitionDef.selectorMissingCountry (competition=dfb-cup)
  package.json           be.error.package.missingId (kind=world)
```

See the [Error Codes Reference](#error-codes-reference) below for a full list of error codes.

---

### `ofm-cli pack <dir>`

Validate a package directory and, if valid, build a `.ofm` archive.
By default the archive goes in the current directory. If you run the command
from the package directory or one of its subdirectories, the archive goes
beside the package in its parent directory. For example, running
`ofm-cli pack .` inside `my-league` writes `../my-league.ofm` if the package ID
is `my-league`. An existing archive at that path is replaced.

```bash
ofm-cli pack my-league
ofm-cli pack my-league --output ~/releases/my-league-1.0.0.ofm
```

**Arguments:**

| Argument | Description |
|----------|-------------|
| `dir` | Package directory to pack |

**Flags:**

| Flag | Default | Description |
|------|---------|-------------|
| `--output <path>` | `<id>.ofm` in the current directory or beside the package as described above | Choose a path outside the package so the archive cannot include itself. |

**Notes:**
- Runs the package's own checks first; if there are errors the archive is not created and a full error list is printed. It does not check a patch's references to its base database (it prints a note saying so): use `validate --base` for that
- Warnings appear before packing and never block it. An unused file still ships in the archive.
- The default filename uses the manifest ID. Without a manifest, packing falls back to the directory name or `package.ofm`. The in-game installer requires a manifest.
- Use an existing output folder outside the source tree.
- The archive includes all files in the directory (data + assets). Non-data files (`.md`, `.txt`, images) are preserved but not parsed by the loader

---

### `ofm-cli info <file.ofm>`

Read and display metadata from a `.ofm` archive without extracting it.

```bash
ofm-cli info my-league.ofm
```

**Arguments:**

| Argument | Description |
|----------|-------------|
| `file` | Path to a `.ofm` file |

**Output:** A table with id, name, version, author, type, license, min game version, base year, description, and a count for each entity collection a package can declare: teams, players, staff, competitions, countries, confederations, and name pools.

---

## Error Codes Reference

### Package-Level Errors (`be.error.package.*`)

| Code | Cause | Parameters |
|------|-------|------------|
| `readFailed` | File could not be opened or parsed | _(file path in output)_ |
| `missingSchema` | File has no top-level `schema` field | _(file path)_ |
| `unknownSchema` | `schema` value is not recognized | `schema` |
| `invalidEntity` | Entity body is malformed or missing required fields | `schema` |
| `missingId` | Entity has an empty `id` field — `kind=world` means the package manifest itself | `kind` (entity type) |
| `missingMetadata` | The package manifest leaves a required field blank: `name`, `version`, `license`, or an explicitly empty `packageType` (omitting `packageType` resolves to `"database"`) | `field` |
| `unreadableGameVersion` | `gameMinVersion` is not a full version of three numbers such as `0.3.0`. The installer refuses the package with the same message | `value` |
| `versionTooOld` | `gameMinVersion` is newer than the game. Only the installer gives this | _(none)_ |
| `invalidPackageId` | `id` is not a plain filename the installer can use: it starts with a dot, ends with a dot or space, contains `/`, `\`, `..`, a control character, or Windows-reserved punctuation (`<`, `>`, `:`, `"`, `\|`, `?`, `*`), is longer than 251 bytes, is a Windows device name (`CON`, `NUL`, `COM1`, `COM¹`…), or is `assets` | `id` |
| `unsupportedFormatVersion` | Package written against a newer `formatVersion` than this build understands | `version`, `supported` |
| `duplicateId` | Two entities of the same type share an `id` | `kind`, `id` |
| `unknownConfederation` | Country references a confederation id that does not exist | `country`, `confederation` |
| `unknownCountry` | Team or player references a country that does not exist | `entity`, `country` |
| `unknownTeam` | A player or staff member references a team `id` that does not exist | `entity`, `team` |
| `unknownRegion` | `defaultFollowedRegions` lists a region id that does not exist | `id`, `field` |
| `tooManyLeagueLegs` | A `LeagueTable` competition cannot finish within a year with this many legs, counting the clubs its selector finds | `name`, `clubs`, `legs`, `maxLegs`, `competition` |
| `tooManyLeagueClubs` | A `LeagueTable` competition has too many clubs to finish even one leg in a year | `name`, `clubs`, `maxClubs`, `competition` |
| `zipSlip` | Archive contains a path traversal attack | _(entry name)_ |
| `symlinkDetected` | Archive contains a symlink | _(entry name)_ |
| `tooManyFiles` | Archive exceeds 10,000 files | — |
| `archiveTooLarge` | Uncompressed content exceeds 1 GB | — |

### Competition-Level Errors (`be.error.competitionDef.*`)

| Code | Cause |
|------|-------|
| `emptyId` | Competition has an empty `id` |
| `emptyName` | Competition has an empty `name` |
| `duplicateId` | Two competitions share an `id` |
| `unknownCountry` | `countryId` references a country that does not exist |
| `unknownRegion` | `regionId` references a region that does not exist |
| `unknownTeam` | `explicit` participant list contains an unknown team id |
| `noParticipants` | `participants` has neither `explicit` nor `selector` |
| `bothParticipantSources` | `participants` has both `explicit` and `selector` |
| `tooFewParticipants` | `explicit` list has fewer than 2 entries |
| `selectorMissingCountry` | Selector `kind` requires `country` but it is absent |
| `selectorMissingRegion` | Selector `kind` requires `region` but it is absent |
| `selectorMissingSource` | `championsOf` selector is missing `sourceCompetition` |
| `selectorCountTooSmall` | `topByReputation` selector `count` is less than 2 |
| `selectorCycle` | `championsOf` dependencies form a cycle |
| `invalidSeasonMonth` | `seasonStartMonth` is not in range 1–12 |
| `invalidSeasonDay` | `seasonStartDay` is not in range 1–31 |
| `berthRequiresLeague` | Berth rule type requires a league-format competition |
| `overlappingFeeders` | Leagues sending clubs to the same domestic division must have exactly the same clubs or no club in common. The error names a shared club and both leagues. |
| `berthRequiresCup` | Berth rule type requires a cup-format competition |
| `berthInvalidRange` | Berth `from`/`to` values are invalid |
| `unsupportedVersion` | `formatVersion` is higher than this build supports |
