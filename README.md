# PocketBook BG Store (bgstore)

An app store for **PocketBook e-readers**, written in Rust. It shows the apps you publish (chitanka-lib,
comics-reader, and later bglib with store integrations), checks whether each one works on the reader, and
**installs, updates and removes** them. Like chitanka-lib and comics-reader, it also runs on **Windows** as a
simulator of the e-reader screen, installing into a simulated reader folder.

- **Compatibility**: firmware and glibc versions, colour and touch screen, and, most reliably, whether the
  firmware's `libinkview.so` has every function the app calls (checked with `dlsym` on the reader).
- **Install / update**: downloads from GitHub Releases, checks the signature and the SHA-256, unpacks
  without leaving a half-installed app.
- **Remove**: removes the app and, if you ask, its settings. Never your books.
- **Recognises copies installed by hand** (by their hash) and offers to update them.
- **Updates itself**.
- **English and Bulgarian**, following the reader's language; **EN / БГ** switches by hand.

---

## How releases work

```text
 store repo (Sm1rfa/bgstore)     each app's repo (e.g. …/chitanka-lib)
 ┌────────────────────────────┐                        ┌──────────────────────────────────────┐
 │ catalog.json  (main branch)│── "github": owner/repo ─▶ Release v0.2.0                        │
 │   which apps the store     │                        │   chitanka-lib-0.2.0.zip             │
 │   offers                   │                        │   manifest.json      ← version, URL, │
 └────────────────────────────┘                        │   manifest.json.sig     SHA-256, …   │
                                                       └──────────────────────────────────────┘
```

1. The store reads **`catalog.json`** from the main branch of the store's repository:
   `https://raw.githubusercontent.com/<owner>/bgstore/main/catalog.json`.
2. For every app it reads **`manifest.json`** and **`manifest.json.sig`** from the app's latest release:
   `https://github.com/<owner>/<repo>/releases/latest/download/manifest.json`. That is a plain download,
   not the GitHub API, so there is no rate limit and no token.
3. The manifest must carry a valid **Ed25519 signature** from a key in `TRUSTED_KEYS` (`core/src/lib.rs`).
   It names the package zip (on the same release) and its SHA-256, so the zip can't be swapped either.

The catalog itself is not signed. It only points at manifests, and an unsigned manifest is rejected, so you
can edit `catalog.json` on GitHub directly.

### The signing key

`bgstore-publish keygen` has already made one:

- the **secret key** is in `%USERPROFILE%\.bgstore\signing.key`, outside every repository.
  **Back it up.** If you lose it, readers will only accept a new key after a store update that trusts it.
  Never commit it.
- the **public key** is in `TRUSTED_KEYS` in `core/src/lib.rs`.

To move to a new key later: add the new public key to `TRUSTED_KEYS`, release the store, sign with the new
key from then on, and drop the old public key in a later store release.

---

## Before the first release

1. The GitHub user name (`Sm1rfa`) is set in **`core/src/lib.rs`** (`STORE_REPO`) and in **`catalog.json`**.
   Change both if the repositories are renamed or moved.
2. Push this folder to GitHub as `bgstore`. `catalog.json` must be on the `main` branch.

## Publishing an app (chitanka-lib, comics-reader, …)

Each app's repository gets a **`store.json`**: the manifest without the parts made at release time (version,
date, package, hashes). Ready-made ones are in `examples/`. Copy them into the app repositories:

| Example | Goes to |
|---|---|
| `examples/chitanka-lib.store.json` | `chitanka-lib/store.json` |
| `examples/comics-reader.store.json` | `comics-reader/store.json` |
| `examples/bglib.store.json` | the future bglib (see "Renaming an app" below) |

Then, for every release (from this folder):

```powershell
cargo run --release -p bgstore-publish -- release --meta ..\chitanka-lib\store.json --version 0.2.0 --github Sm1rfa/chitanka-lib --file ..\chitanka-lib\dist\chitanka.app --out ..\chitanka-lib\release
```

It writes `chitanka-lib-0.2.0.zip`, `manifest.json` and `manifest.json.sig` into `release\`. Create the GitHub
release **`v0.2.0`** in that repository and attach the three files. Once GitHub marks it as the latest
release, every store sees it.

Notes:

- `--file SRC` puts the file into the package under its own name; `--file SRC=PATH` puts it at `PATH`
  (relative to the reader's `applications` folder, e.g. `--file dist\bgstore\bgstore=bgstore/bgstore`).
- `release` reads the previous release's manifest and keeps its list of hashes (`known`), adding the new
  one. That's how the store recognises the version of a copy someone installed by hand.
- `--tag` sets a tag other than `v<version>`. `--previous` reads the earlier manifest from a URL or file.

### What `store.json` says

```json
{
  "id": "chitanka-lib",
  "name":    { "en": "Chitanka", "bg": "Читанка" },
  "summary": { "en": "…", "bg": "…" },
  "changelog": { "en": "…", "bg": "…" },
  "main": "chitanka.app",
  "data_dirs": ["system/config/chitanka-lib"],
  "user_dirs": ["Chitanka"],
  "replaces": [],
  "requires": {
    "min_firmware": "5.19",
    "min_glibc": "2.17",
    "symbols": ["InkViewMain", "Stretch", "…"],
    "optional_symbols": [ { "name": "OpenBook", "without": { "en": "Books open from the Library…", "bg": "…" } } ],
    "color": "none | recommended | required",
    "touch": true
  }
}
```

| Field | Meaning |
|---|---|
| `id` | Lowercase letters, digits, `-`, `_`. Must match the catalog entry. |
| `main` | The program file in the `applications` folder. Used to find copies installed by hand. |
| `data_dirs` | Settings folders, relative to `/mnt/ext1`. They **must** be inside `system/config/`; the store refuses any other path, so "remove settings" can never delete anything else. |
| `user_dirs` | The user's own files (downloaded books). **Never removed**; the store only says they stay. |
| `requires.symbols` | `libinkview.so` functions the app can't start without. If the firmware lacks one, the app shows as not compatible and can't be installed. List what your `req!` macro loads. |
| `requires.optional_symbols` | Functions the app can do without (your `opt!` ones), with what the user loses. A missing one gives "Works with limits". |
| `requires.color` | `recommended` gives "Works with limits" on black-and-white readers; `required` blocks them. |

## Publishing the store itself

GitHub Actions does it (`.github/workflows/release.yml`):

| When | What happens |
|---|---|
| Pull request | Tests and the PocketBook build. The built files are kept as a workflow artifact. |
| Push to `main` | Tests, build, and a signed release with the next patch version: `v1.0.0` first, then `v1.0.1`, `v1.0.2` … |
| Actions → *Build and release* → *Run workflow* | The same, but you choose `patch` / `minor` / `major`, or type an exact version. |

Pushes that only change `*.md`, `catalog.json` or `examples/` make no release: readers pick up `catalog.json`
straight from `main`.

Each release carries `bgstore-<version>.zip`, `manifest.json`, `manifest.json.sig` and `bgstore.zip` (the
same zip under a fixed name). Link to it from the website; it always gives the newest store:
`https://github.com/Sm1rfa/bgstore/releases/latest/download/bgstore.zip`.
The release notes, and the changelog shown in the store, are the commit messages since the last release.
The version is the tag; the workflow writes it into `Cargo.toml` before building, so the version in
`Cargo.toml` on `main` doesn't need changing.

**One-time setup:** in the repository on GitHub, open *Settings → Secrets and variables → Actions → New
repository secret*, name it `BGSTORE_SIGNING_KEY`, and paste the contents of
`%USERPROFILE%\.bgstore\signing.key`. The workflow stops if the secret is missing, or if its key isn't in
`TRUSTED_KEYS`.

By hand, without Actions:

```powershell
.\publish-store.ps1 -Version 1.0.0 -Repo Sm1rfa/bgstore
```

It builds for the reader and writes the release files into `release\`. Attach them to the release `v1.0.0`.
The store package holds `bgstore.app` (the launcher script) and `bgstore/bgstore` (the program).

### How the store updates itself

A running program can't safely replace its own file on the reader's FAT32 storage. So when the store installs
its own update, it writes the new program as `bgstore/bgstore.new` and asks you to close it. The next time you
start it, the launcher script `bgstore.app` moves `bgstore.new` into place before starting the program.

## Renaming an app (chitanka-lib → bglib)

Publish bglib with a `replaces` entry (see `examples/bglib.store.json`) and add it to `catalog.json`. On a
reader that has Chitanka, bglib shows **"Replaces chitanka-lib"** with an **Update** button. Updating:

1. installs `bglib.app`,
2. removes `chitanka.app`,
3. moves `system/config/chitanka-lib` to `system/config/bglib` (if bglib has no settings yet). bglib then has to
   read the same `state.txt` format, or convert it on its first start.

The books folder (`/mnt/ext1/Chitanka`) is left where it is; list it in bglib's `user_dirs`. Once everyone has
moved, remove the chitanka-lib entry from `catalog.json`.

---

## On the reader

### First install

1. Download the store's zip from its GitHub release and unpack it.
2. Connect the reader by USB and copy **`bgstore.app`** and the **`bgstore`** folder into the reader's
   `applications` folder.
3. Start **bgstore** from the **Applications** menu.

After that, the store updates itself.

### Screens

| Screen | What it shows |
|---|---|
| **Apps** | Every app in the catalog: installed version, the newest version, compatibility, and **Install** / **Update**. Tap a row for details. |
| **App details** | Description, size, release date, compatibility with every reason, what's new, **Install** / **Update** / **Reinstall** and **Remove**. Remove asks: keep the settings, remove them too, or cancel. |
| **This reader** | Model, firmware, screen, colour, touch, glibc, store version, and the catalog URL in use. |

Toolbar: **Apps · This reader · Refresh · EN/БГ · Exit**. Long lists are split into pages (swipe, the page
keys, or ‹ ›).

### Where things are

| | |
|---|---|
| Apps | `/mnt/ext1/applications/` |
| What the store installed | `/mnt/ext1/system/config/bgstore/installed.json` |
| Settings | `/mnt/ext1/system/config/bgstore/settings.txt` (`lang=auto\|en\|bg`) |
| Another catalog | put its URL into `/mnt/ext1/system/config/bgstore/catalog.txt` |
| Log | `/mnt/ext1/system/config/bgstore/log.txt` (the device facts the store found are logged at start) |
| Downloads in progress | `/mnt/ext1/system/config/bgstore/tmp/` |

---

## Try it on Windows

```powershell
.\test-local.ps1
```

It signs a local test catalog made from `..\chitanka-lib\dist\chitanka.app` and
`..\comics-reader\dist\comics-reader.app`, then opens the simulator. Apps are installed into
`test-repo\ext1\applications`, never onto the PC. `.\test-local.ps1 -Shots` walks through install and remove
without a window and saves screenshots in `test-repo\shots\`.

The simulator by itself:

```powershell
cargo run --release -- --catalog FILE-OR-URL --root DIR --model "PocketBook 634" --firmware 6.5 --missing OpenBook
```

| Option | |
|---|---|
| `--root DIR` | the simulated `/mnt/ext1` (default `%LOCALAPPDATA%\bgstore\ext1`) |
| `--catalog` | catalog URL or file (default: the GitHub one, or `catalog.txt` under `--root`) |
| `--model`, `--firmware`, `--glibc` | the simulated reader. A model name with "Color" in it counts as a colour screen. |
| `--missing NAME` | pretend the firmware lacks this `libinkview` function (repeatable) |
| `--trust-key HEX` | also accept this public key |
| `--lang`, `--size`, `--scale`, `--shots DIR` | as in chitanka-lib |

Tests (versions, paths, signatures, compatibility, install / update / remove / replace / self-update):

```powershell
cargo test --workspace
```

## Build for the PocketBook

Same toolchain as chitanka-lib and comics-reader:

```powershell
.\build-pocketbook.ps1
```

It writes `dist\bgstore.app` (launcher) and `dist\bgstore\bgstore` (a 32-bit ARM program for glibc 2.17+,
about 2.8 MB). No PocketBook SDK is needed: `libinkview.so` is loaded at runtime.

---

## Code layout

| Path | Purpose |
|---|---|
| `core/` | **bgstore-core**, shared by the store and the release tool. |
| `core/src/manifest.rs` | `catalog.json` and `manifest.json` formats, path safety rules, GitHub URLs. |
| `core/src/sign.rs` | Ed25519 signatures, SHA-256, hex. |
| `core/src/compat.rs` | The compatibility check (`Device`, `Requires` → `Compat` with reasons). |
| `core/src/install.rs` | Install / update / remove, `installed.json`, hand-installed copies, `replaces`, deferred self-update. |
| `core/src/fetch.rs` | HTTPS (rustls, built-in root certificates) or local files; downloads with size and hash checks. |
| `core/src/version.rs` | Version numbers, including firmware strings such as `U743.6.8.2056`. |
| `app/` | **bgstore**, the store. `app.rs` screens, `jobs.rs` background downloads, `i18n.rs` texts; `render.rs`, `gesture.rs`, `geom.rs` are shared with chitanka-lib. |
| `app/src/platform/pocketbook.rs` | InkView backend: drawing, input, Wi-Fi, device model and firmware, `dlsym` checks, glibc version. |
| `app/src/platform/desktop.rs` | Windows simulator and the `--shots` smoke test. |
| `publish/` | **bgstore-publish**: `keygen`, `pubkey`, `release`, `sign`, `verify`. |
| `launcher/bgstore.app` | The launcher script (LF line endings, kept by `.gitattributes`). |
| `catalog.json` | The live app list. |
| `store.json` | The store's own release metadata. |

## Not yet checked on a real reader

- **The launcher script.** The firmware starts it like any `.app` (KOReader does the same), but this hasn't
  been tried yet.
- **New apps appearing straight away.** Whether an app the store installs appears in the Applications menu
  at once or only after the menu is reopened may depend on the firmware.
- **Colour detection.** InkView has no "is colour" call, so the store reads the model name (`GetDeviceModel()`
  containing "Color"). Check **This reader** on your Verse Pro Color.
- **Firmware version.** `GetSoftwareVersion()` is read as `<model code>.<major>.<minor>.<build>`. The raw text
  is shown on **This reader** and in the log, so you can check the parsing.
