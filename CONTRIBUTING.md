# Contributing to UTILHELP

Thanks for your interest in improving UTILHELP. Bug reports, feature ideas, documentation fixes, and pull requests are welcome.

## Before you start

- Search existing [issues](https://github.com/al1ster13/UTILHELP/issues) to avoid duplicates.
- For bugs and feature requests, use the issue templates.
- For security issues, follow [SECURITY.md](SECURITY.md) and report privately.
- For large changes, open an issue first to discuss the approach.

## Development setup

Requirements:

- Windows 10/11 x64;
- Rust (stable, edition 2024);
- Node.js and npm;
- Microsoft Edge WebView2 (built into Windows 11).

Install dependencies and run the app:

```powershell
npm install
npm run tauri dev
```

Build the release installer:

```powershell
npx tauri build
```

The installer is written to `target\release\bundle\nsis\`.

## Tests and checks

Run these before opening a pull request:

```powershell
npm test
npm run build
cargo test --workspace
cargo check --workspace --all-targets
```

Keep the build free of new compiler warnings.

## Project layout

- `crates/utilhelp-core` — core logic: catalog, Auto-Discovery, system scan, downloads, library, updates, integrations;
- `src-tauri` — Tauri shell, commands, tray, background update checks, notifications;
- `src` — React 19 and TypeScript interface, themes, and i18n;
- `catalog/catalog.json` — built-in catalog of programs and drivers.

## Coding guidelines

- Keep changes focused; avoid unrelated refactoring in the same pull request.
- Follow the existing code style and patterns.
- Keep code comments in Russian to match the existing codebase.
- Add user-facing strings to `src/lib/i18n.ts` for both Russian and English.
- Do not commit `target/`, `dist/`, `node_modules/`, local data, logs, or secrets.
- Write commit messages in simple, clear English.

## Pull requests

- Describe what changed and why.
- List the checks you ran and their results.
- Include screenshots or a short recording for visible UI changes.
- Keep pull requests small enough to review comfortably.
- By contributing, you agree that your contributions are licensed under the MIT License.

## Code of conduct

By participating in this project, you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
