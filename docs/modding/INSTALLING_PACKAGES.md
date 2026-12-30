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

You can have multiple `.ofm` packages installed at once. When you start a new game and select a world, you choose one package. The game does **not** automatically merge packages.

However, packages can be designed to work together. A `patch` package can overlay entities on top of a `database` package — if you load them both in the same game setup (a future feature), the engine merges them with last-wins-by-id semantics.

For now, each new game uses exactly one installed package.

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
