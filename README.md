<p align="center">
  <a href="README.ru.md">Русский</a> ·
  <b>English</b>
</p>

<div align="center">

<img src="assets/readme/en/banner.png" width="100%" alt="UTILHELP — programs, drivers and updates, made simple" />

# UTILHELP

**A fast and lightweight way to install and update programs and drivers on Windows.**

It finds the latest versions for you, downloads installers, and helps keep your PC up to date — without digging through vendor websites.

![Version](https://img.shields.io/badge/version-2.1.0-e4e4e7?style=flat-square&labelColor=0e0e11&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-10%2F11%20x64-f4f4f5?style=flat-square&labelColor=0e0e11&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-f4f4f5?style=flat-square&labelColor=0e0e11&logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-v2-f4f4f5?style=flat-square&labelColor=0e0e11&logo=tauri&logoColor=white)
![React](https://img.shields.io/badge/React-19-f4f4f5?style=flat-square&labelColor=0e0e11&logo=react&logoColor=white)
![License](https://img.shields.io/badge/license-MIT-f4f4f5?style=flat-square&labelColor=0e0e11)
[![SourceForge](https://img.shields.io/badge/SourceForge-utilhelp-f4f4f5?style=flat-square&labelColor=0e0e11&logo=sourceforge&logoColor=white)](https://sourceforge.net/projects/utilhelp/)

[![Download for Windows](https://img.shields.io/badge/Download_for_Windows-f4f4f5?style=for-the-badge&logo=windows11&logoColor=0e0e11)](https://github.com/al1ster13/UTILHELP/releases)

**Release coming soon**

</div>

<img alt="UTILHELP overview: greeting, system stats, available updates and quick actions" src="assets/readme/en/cover.png" width="100%">

<table align="center">
  <tr>
    <td align="center" width="33%"><h3>One click</h3>Found a program or driver? Press the button. UTILHELP downloads the installer and starts it for you.</td>
    <td align="center" width="33%"><h3>No hunting for websites</h3>Latest versions and download links are collected from trusted sources automatically.</td>
    <td align="center" width="33%"><h3>Beginner-friendly</h3>Russian and English UI, clear actions and hints. No command line needed.</td>
  </tr>
</table>

**UTILHELP** is a lightweight native Windows client that helps keep your system in order: it scans installed programs and drivers, finds their latest versions, downloads installers with SHA-256 verification, and keeps them in a handy library. Built with **Rust** and **Tauri v2**; the interface uses **React 19** and **TypeScript**.

> **In plain words:** install a program or update a driver in a couple of clicks. UTILHELP finds the latest version, downloads the installer, and offers to run it — no manual version checks or vendor website searches.

## Who is it for

UTILHELP is made for everyday Windows users who want a fast, simple way to keep their PC in good shape:

- **Install programs.** No need to search for an "official website" and worry about downloading the wrong file: the catalog collects the apps you need in one place.
- **Update programs.** The app shows what is already installed, what has a newer version, and helps update everything in a few clicks.
- **Update drivers.** Check drivers and install updates from one window, without visiting hardware vendors' websites.
- **Set up a new PC quickly.** Scanning shows installed programs, drivers, hardware, and what is missing.
- **No technical background required.** Russian and English interface, clear buttons and hints; no command-line knowledge needed.

## Getting started

1. Launch UTILHELP.
2. Click **"Scan system"** on the home screen. The app checks installed programs, drivers, and hardware.
3. Check the **"Available updates"** and **"Recommended for your PC"** sections — they show what can be updated or installed.
4. If Windows shows an administrator confirmation window (UAC), click **"Yes"**. This is the standard Windows prompt before installing programs and drivers.

### Install or update a program

1. Open the **"Programs"** section.
2. Find the program using search or pick a category.
3. Click **"Install"** or **"Update"**.
4. UTILHELP finds the latest version, downloads the installer, and launches it. The installer may ask for UAC confirmation — accept it.
5. The downloaded file stays in the **"Library"** section and in the `UHDOWNLOAD` folder, so you can run the installation again later.

<img alt="Programs section: search, categories, install statuses and download buttons" src="assets/readme/en/programs.png" width="100%">

<sub>Programs section: search, categories, install status and action buttons.</sub>

### Check and update drivers

1. Open the **"Drivers"** section and the **"Driver updates"** tab.
2. Click **"Check drivers"**. UTILHELP checks installed drivers and compares them with available updates.
3. Tick the items you need or click **"Select all"**.
4. Click **"Install selected"**. Progress is shown for each item.
5. If a driver has to be downloaded from AMD's website (Adrenalin or Ryzen Master), the app opens the official AMD page — download and install the file from there.

<img alt="Drivers section: driver and component catalog with filters and download buttons" src="assets/readme/en/drivers.png" width="100%">

<sub>Drivers section: driver and component catalog, hardware-based matching, and driver updates.</sub>

### Good to know

- **Where do files go?** To the `UHDOWNLOAD` folder (usually `C:\Users\<name>\Downloads\UHDOWNLOAD`) and to the "Library" section inside the app.
- **Do I need to open the installer myself?** For programs — usually no: UTILHELP downloads and launches the installer. For driver batch items without a verified SHA-256 or non-installer files, UTILHELP saves the file and asks you to run it manually from "Library".
- **Why does UAC show up sometimes?** Windows does not allow installing programs and drivers without administrator rights. This is normal.
- **Do I need an internet connection?** Yes, for finding updates and downloading files. Offline, the app shows its built-in catalog and cached data.

## What it can do

| Feature | What it does |
|---|---|
| **System overview** | Shows hardware, installed programs, available updates, and personalized recommendations for your PC. |
| **Programs** | A catalog of programs organized by category: cards and list views, search, filters, favorites. |
| **Drivers** | A catalog of drivers and components plus the **Driver Update Center**: finds missing and outdated drivers and installs them in batches with progress. |
| **Auto-Discovery** | Finds the latest versions and direct installer links automatically. No manual link editing. |
| **Downloads** | Queue, pause, resume, checksum verification, path traversal and file name collision protection. |
| **Library** | All downloaded files in `UHDOWNLOAD`: run installers, extract archives, reveal in rustyfiles, delete. |
| **Interface** | Frameless window with Mica, Mica Alt and Glass backdrops, a color theme catalog, live RU/EN switching, and a greeting based on the Windows user name. |
| **Integrations** | rustyfiles, HyperDownload (aria2 JSON-RPC), rarchive, and registration as an external tool. |
| **Tray and autostart** | Left-click on the tray icon shows the main window, right-click opens a custom tray panel (open, check updates, driver center, autostart toggle, quit). Closing hides the window to the tray by default (configurable). |
| **Background and notifications** | Background update checks every 2 hours, native Windows toasts that open the matching item and trigger self-update. |

## How it works inside

```mermaid
flowchart LR
    UI["React 19 + Tauri v2"] --> CORE["utilhelp-core"]

    subgraph CORE_BOX [Application core]
        direction TB
        SCAN["System scanner: registry and WinAPI"]
        DISC["Auto-Discovery: versions and links"]
        DL["Download manager: queue, resume, SHA-256"]
        LIB["Library: UHDOWNLOAD"]
        INT["Integrations"]
    end

    CORE --> SCAN & DISC & DL & LIB & INT
    DISC --> SOURCES["GitHub Releases · WinGet · Scoop · JSON API · HTML · HTTP-latest"]
    INT --> EXT["rustyfiles · HyperDownload · rarchive"]
```

1. **Scanning.** UTILHELP reads the Windows registry and uses WinAPI to collect installed programs, drivers, CPU, GPU, RAM, OS, and disks. Auto-scan runs at startup and periodically while the app is running.
2. **Finding updates.** For each catalog entry, Auto-Discovery resolves the latest version and download link from GitHub Releases, WinGet manifests, Scoop manifests, JSON APIs, vendor HTML pages, HTTP-latest, or static fallbacks.
3. **Downloading.** Installers are saved to `UHDOWNLOAD` with pause and resume support via `Range`. When SHA-256 is present, it is verified and a mismatch cancels installation. Automatic self-update requires a GitHub release `digest` (SHA-256) and HTTPS.
4. **Installation and library.** Downloaded files are available in the library: launch installers (UAC via ShellExecute, MSI via `msiexec`), extract ZIP/7z/RAR archives with the built-in `rarchive`, reveal in rustyfiles, and delete.
5. **News and updates.** The app follows news and catalog updates, checks its own updates via GitHub Releases, and installs them with a restart.

## Features in detail

### Catalog and Auto-Discovery

- A built-in catalog of programs, drivers, and system components organized by category.
- Update sources: GitHub Releases, WinGet, Scoop, JSON API, vendor HTML pages, HTTP-latest, and static links.
- System tray panel: custom lightweight popup window with quick actions, keyboard navigation and live theme sync.
- The catalog and news periodically refresh from the UTILHELP server; when offline, cached and built-in data are used. The source address can be changed or cleared in Settings.
- You can extend the local catalog with `catalog.local.json`: an entry with the same `id` replaces the built-in one, and `hidden: true` hides it.

### Driver Update Center

The **"Drivers" → "Driver updates"** tab:

- checks drivers through Windows Update Agent and the UTILHELP catalog (Windows Update items are offered as driver updates, catalog items are marked missing or outdated when installed drivers match);
- supports checkboxes and bulk "Select all / Clear selection" actions, plus stopping an active batch between items;
- installs selected updates sequentially and waits for installer exit codes: auto-run in a batch is restricted to `.exe`/`.msi` installers with a verified SHA-256 (other downloads are saved to the library as "downloaded — run manually");
- Windows Update driver installation runs through a built-in PowerShell helper with a UAC prompt;
- for AMD Adrenalin and Ryzen Master, opens the official AMD download page.

### Downloads and library

- Download queue with pause and resume (`.uhpart`), SHA-256 verification from the manifest, and Mark of the Web.
- File name sanitization and path traversal protection; writes go only to the downloads folder.
- The library keeps real files in `UHDOWNLOAD` and `downloads.json`.
- Supports launching installers, extracting ZIP/7z/RAR archives, rustyfiles integration, and deleting files.

### Integrations

- **rustyfiles** — open folders and files, supports `<folder>`, `--select`, `--downloads`, `--hd-follow=<gid>`.
- **HyperDownload** — passes links via aria2 JSON-RPC.
- **rarchive** — extracts archives.
- **External tool** — registers in `App Paths` (`HKCU`) and Quick Command.

### Interface

- Frameless window with a custom title bar and selectable backdrops: none, Mica, Mica Alt or Glass.
- **Theme catalog**: dark and light palettes — from Graphite, Midnight, Emerald and Crimson to Catppuccin, Tokyo Night, Gruvbox, Monokai and Solarized.
- Live RU/EN switching without restart; settings apply immediately.
- The home screen greeting uses the Windows user name (`USERNAME`), not the computer name.

<img alt="Interface settings: a color theme catalog with dark and light palettes" src="assets/readme/en/themes.png" width="100%">

<sub>Theme catalog: dark and light palettes, applied immediately and saved in settings.</sub>

## Install and run

Prebuilt packages are published in [Releases](https://github.com/al1ster13/UTILHELP/releases). If there is no release yet, build the app from source — the installer is produced as `UTILHELP_2.1.0_x64-setup.exe`.

**Requirements:**

- Windows 10/11 x64;
- WebView2 (built into Windows 11);
- to build from source: Rust 1.100+, Node.js 20+, MSVC Build Tools.

### Build from source

```powershell
git clone https://github.com/al1ster13/UTILHELP.git
cd UTILHELP

npm ci
npm test
cargo test --workspace

npx tauri build
```

Build artifacts:

- `target/release/utilhelp.exe` — the app;
- `target/release/bundle/nsis/UTILHELP_2.1.0_x64-setup.exe` — the installer.

For development, run two processes:

```powershell
npm run dev        # Vite on http://localhost:1420
cargo run -p utilhelp
```

## CLI

```text
utilhelp                           open the window
utilhelp <folder>                  open a folder in the library
utilhelp --folder <folder>         open a folder in the library
utilhelp --download <url>          download a file to UHDOWNLOAD
utilhelp --open <path>             open a folder or file in rustyfiles without a window
utilhelp --register-integration    register the tool in HKCU
utilhelp --unregister-integration  remove the registration
utilhelp --minimized               start hidden in the system tray
utilhelp --version | --help
```

A second instance passes its arguments to the first one through single-instance and shows the window.

## Hotkeys

| Keys | Action |
|---|---|
| `Ctrl+F` | Search the current page; if there is no search field — open "Programs" and focus the search |
| `Ctrl+S` | Scan the system |
| `F5` | Refresh the catalog and find the latest versions |
| `Ctrl+D` | Open or close the downloads panel |
| `Ctrl+1…6` | Jump to a section: "Overview", "Programs", "Drivers", "Library", "News", "Settings" |
| `Esc` | Close a confirmation, update dialog, detail card, or the downloads panel |

## Data and paths

| What | Path |
|---|---|
| Settings, cache, logs | `%APPDATA%\UTILHELP\data` |
| Downloads | `%USERPROFILE%\Downloads\UHDOWNLOAD` |
| Local catalog | `%APPDATA%\UTILHELP\data\catalog.local.json` |
| Release snapshot | `...\data\resolved.json` |
| Scan cache | `...\data\scan_cache.json` |
| Driver check cache | `...\data\cache\driver_updates\scan.json` |
| Notified versions | `...\data\notified_updates.json` |

## Project layout

```text
UTILHELP/
├─ Cargo.toml                     workspace: utilhelp-core and the Tauri shell
├─ catalog/catalog.json           built-in program and driver catalog
├─ crates/utilhelp-core/src/
│  ├─ discovery/                  GitHub, WinGet, Scoop, JSON API, HTML, HTTP-latest
│  ├─ scan/                       registry, drivers, hardware
│  ├─ driver_updates/             driver scanning and installation, WUA helper
│  ├─ integrations/               rustyfiles, HyperDownload, rarchive, registration
│  ├─ service/                    AppService — core facade (mod.rs, drivers.rs, library.rs)
│  ├─ downloads.rs                download manager
│  ├─ library.rs                  library and downloads.json
│  ├─ news.rs, updates.rs         news and updates
│  └─ catalog.rs, settings.rs, paths.rs, model.rs, events.rs, util.rs, version.rs
├─ src-tauri/src/                 Tauri commands, tray, tray panel window, CLI, backdrop, background tasks
├─ src/                           React UI, domain hooks (src/hooks/), settings sections, theme catalog
├─ assets/                        app icon and README images
├─ integration/                   Quick Command and add-on entry template
└─ scripts/                       icon generation
```

## Tech stack

| Layer | Stack |
|---|---|
| Core | Rust 2024, `tokio`, `reqwest`, `serde`, `regex`, `url` |
| Shell | Tauri v2, `window-vibrancy` (Mica), `rfd`, `tauri-plugin-single-instance` |
| UI | React 19, TypeScript, Vite 8, `lucide-react`, `simple-icons` |
| Windows | `winreg`, `windows-sys` |
| Archives | `rarchive` |

## Testing

```powershell
# Frontend: 150 tests
npm test

# Rust core and Tauri shell
cargo test --workspace
```

Live checks (require network or installed components):

```powershell
cargo test -p utilhelp-core discovery_live -- --ignored --nocapture
cargo test -p utilhelp-core scan_live -- --ignored --nocapture
cargo test -p utilhelp-core hyperdownload_live -- --ignored --nocapture
cargo test -p utilhelp-core update_live -- --ignored --nocapture
```

## Security

- Only `http` and `https` are allowed; catalog and update sources use HTTPS.
- SHA-256 from WinGet/Scoop/JSON API is verified before launching an installer; a mismatch deletes the file.
- File names are sanitized, and writes go only to the downloads folder; archive paths with `..`, absolute paths, or links are rejected.
- News and release notes HTML is sanitized with `ammonia`.
- Windows Update driver installation runs through a built-in PowerShell helper with UAC confirmation.

## FAQ

**Is it safe?**  
UTILHELP gets program links from trusted sources: GitHub Releases, WinGet, Scoop, vendor websites, and APIs. Links are not edited by hand. When a manifest provides SHA-256, the app verifies the checksum and does not run the file on a mismatch.

**Where are installers downloaded?**  
To the `UHDOWNLOAD` folder in your Downloads. All downloaded files are also visible in the "Library" section.

**Do I need to be an administrator?**  
No, not for launching and scanning. Windows asks for administrator rights only when installing programs and drivers, as with a normal installer.

**Why do AMD Adrenalin and Ryzen Master open AMD's website?**  
AMD's official files cannot be reliably downloaded automatically: the site requires manual selection and download. So UTILHELP opens the official AMD page where you can download the file yourself.

**The app does not start — what should I check?**  
Make sure you have Windows 10/11 x64 and WebView2 installed (it is built into Windows 11). If the problem remains, download the latest release from Releases or rebuild the app using the instructions below.

## Contributing

- [Contributing guide](CONTRIBUTING.md) — build, tests, and pull request rules.
- [Security policy](SECURITY.md) — how to report a vulnerability privately.
- [Code of conduct](CODE_OF_CONDUCT.md) and [support](SUPPORT.md).

## License

Released under the **MIT** license (see [LICENSE](LICENSE)).

Third-party icons: [Simple Icons](https://simpleicons.org/) (CC0), [Lucide](https://lucide.dev/) (ISC).  
Integration with [rustyfiles](https://github.com/gelenmedya/rustyfiles) and HyperDownload.
