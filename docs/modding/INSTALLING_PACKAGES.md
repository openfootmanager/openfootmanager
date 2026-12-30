# Installing Packages

This guide is for players who want to install community-created `.ofm` packages.

---

## In-Game Installation (Recommended)

1. Open **New Game** and complete the manager details.
2. On **Build Your World**, choose **Install Package (.ofm)** beside **Databases**.
3. Select the archive. When it appears in the list, select it to use it in this career.

The installer checks the package and copies it as `<id>.ofm` using the manifest ID.
Installing another version with the same ID replaces that copy.

---

## Manual Installation

1. Find your row and build in the [Linux, macOS and Windows data folder table](../SAVE_SYSTEM_DESIGN.md#stable-and-nightly-keep-separate-folders-583).
   Stable and nightly keep separate copies. Updates within one channel share its folder.
2. Open the `packages` folder directly inside that data folder. Create it if needed.
3. Copy the archive there as `<id>.ofm` and restart the game. For example, a package
   with `"id": "my-league"` goes in `packages/my-league.ofm`. The game can list a
   renamed archive but will look for the ID when starting the career.

---

## Inspecting a Package Before Installing

Before installing an unfamiliar `.ofm` file, use `ofm-cli info` to see its contents:

```bash
ofm-cli info some-package.ofm
```

Output:

```
┌─────────────────────┬───────────────────────────────────┐
│ id                  │ german-bundesliga-2026             │
│ name                │ German Bundesliga 2026             │
│ version             │ 2.1.0                              │
│ author              │ Community Pack Authors             │
│ type                │ database                           │
│ license             │ CC-BY-4.0                          │
│ min game version    │ 0.3.0                              │
│ base year           │ 2026                               │
│ teams               │ 36                                 │
│ players             │ 720                                │
│ competitions        │ 4                                  │
└─────────────────────┴───────────────────────────────────┘
```

---

## Multiple Packages and Merging

Leave everything unselected for a random world. To use packages, select one or more
databases on **Build Your World**. You can add patches and artwork. The screen
requires at least one `database` before you can continue with any packages.

**Selection order matters.** The game loads `database` and `assets` packages together
first, then all `patch` packages. Each group follows the order you selected them,
even though the screen lists artwork under **Patches**. Deselect a package and
select it again to move it to the end of its group.

If two packages define the same kind of record with the same ID, the later one
replaces the whole record. For example, a patch replaces a database's club even
if you selected the patch first. If two patches change that club, the last patch
you selected wins. Name pools follow the same rule by country code.

- **Warnings allow play.** The screen compares clubs, competitions, countries and
  confederations. It warns if a definition differs from the current winner and
  both packages belong to the same group.
  Identical records and patches overriding a database give no warning. Players and
  staff can also be replaced silently.
- **Errors block play.** A repeated package ID blocks **Next**. Repeating an entity ID
  within the same kind in a single package is also an error. At startup the combined
  world must have clubs and pass validation. A patch that refers to a missing
  club can therefore install successfully but fail at startup.

To check a patch against its database before distributing it, run
`ofm-cli validate my-patch --base my-league`. Repeat `--base` for more packages.

---

## Removing a Package

Use **Remove** on **Build Your World** to delete the archive and its extracted artwork.
Existing careers keep their world data but can lose the artwork.

---

## Troubleshooting

**Package doesn't appear after installation**
- Make sure the file has a `.ofm` extension (not `.ofm.zip`)
- Restart the game if you placed the file manually
- Check the build's data folder. A package installed in stable will not appear in nightly.
- If the installer refuses the file, check its `gameMinVersion` and run `ofm-cli validate <path>`.

**"Invalid package" error when starting a new game**
- The package may be corrupt; try re-downloading it
- Use `ofm-cli validate <path>` to check if the package is structurally valid

**Game crashes when loading a world**
- Enable debug logging and check the log file for details
- Report the issue on GitHub with the package file attached
