# Security Policy

## Supported versions

Security fixes are provided for the latest released version of UTILHELP.

| Version | Supported |
|---|---|
| Latest release (2.1.x) | Yes |
| Older versions | No |

## Reporting a vulnerability

Please do **not** report security issues in public GitHub issues, discussions, or pull requests.

Use one of these private channels:

1. **GitHub Security Advisories** (preferred): open the repository **Security** tab and click **Report a vulnerability**.
2. **Email**: [utilhelp@yandex.com](mailto:utilhelp@yandex.com) with `UTILHELP security` in the subject.

Please include:

- UTILHELP version and Windows version;
- a clear description of the issue and its impact;
- steps to reproduce or a proof of concept;
- affected files, URLs, or log fragments if available.

Do not include passwords, tokens, or other sensitive data. If a proof of concept is needed, keep it minimal and describe the impact rather than publishing exploit details.

## Scope

In scope:

- UTILHELP desktop application code (`crates/utilhelp-core`, `src-tauri`, `src`);
- update and download verification logic;
- local file handling, library extraction, and autostart/tray integration;
- the bundled catalog data and update feed handling in this repository.

Out of scope:

- vulnerabilities in third-party installers, drivers, or vendor websites;
- issues that require an already compromised machine or administrator access the attacker does not have;
- social engineering or denial-of-service against third-party services.

## What to expect

Reports are reviewed on a best-effort basis. If the report is valid, a fix and coordinated disclosure will be prepared before public details are published. Please allow reasonable time for a response before disclosing the issue publicly.
