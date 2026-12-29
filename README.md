# WSL Harbor

A lightweight desktop application to manage Windows Subsystem for Linux (WSL)
distributions - dashboard, install, backup/restore, clone, settings, themes,
system tray and disk mounting.

Built with [Tauri](https://tauri.app/) (Rust) and [React](https://react.dev/)
(TypeScript). Maintained by **Abdullah ([@aboudeif](https://github.com/aboudeif))**.

![WSL Harbor distribution list with Harbor actions on each card](docs/screenshots/main-distro-list-en.png)

*Screenshot: demo/mock data only - not a real machine (labelled in the
image). Current WSL Harbor build: anchor logo in the header and the
Harbor feature actions directly on each distribution card. Arabic RTL:
[main-distro-list-ar.png](docs/screenshots/main-distro-list-ar.png).*

## Attribution - based on WSL UI

WSL Harbor is a **fork of [WSL UI](https://github.com/octasoft-ltd/wsl-ui)
v0.21.0 by [Octasoft Ltd](https://www.octasoft.co.uk)**, used under the GNU
General Public License v3.0. All original copyrights and author rights of
Octasoft Ltd and the WSL UI contributors are preserved; see
[NOTICE](NOTICE), [CREDITS.md](CREDITS.md) and [LICENSE](LICENSE).

WSL Harbor is **not affiliated with, sponsored by, or endorsed by Octasoft
Ltd**, and Octasoft Ltd is not responsible for this fork or its releases.
"WSL UI" and "Octasoft" are trademarks of Octasoft Ltd - see
[TRADEMARK](TRADEMARK). Please report WSL Harbor issues in this repository,
not upstream.

## What changed in this fork

- Renamed to **WSL Harbor** (package `wsl-harbor`, version reset to 1.0.0)
  with a new harbor/anchor icon. The upstream name/logo are removed from
  the UI (header, About, help, rating prompt, all locales), installer and
  screenshots; nominative attribution only (About page, NOTICE, CREDITS,
  TRADEMARK), as required by the upstream trademark policy. A branding
  guard test (`src/branding.test.ts`) fails CI if the old name/logo ever
  returns to a UI surface.
- **Telemetry removed completely**: the optional Aptabase analytics
  integration, its opt-in dialog, settings tab and strings are deleted.
  WSL Harbor collects no analytics.
- **No upstream update channel**: no update checks against Octasoft
  infrastructure; releases are published only from this repository.
- Microsoft Store / MSIX packaging and the upstream release-please pipeline
  removed; releases are Windows NSIS/MSI installers (x64 + ARM64) with
  `SHA256SUMS`, built by GitHub Actions on version tags.
- Documentation, privacy policy, security policy and issue templates
  re-pointed to this repository.

Everything else - features, translations and behaviour - is inherited from
WSL UI v0.21.0 unless noted in [CHANGELOG.md](CHANGELOG.md).

## Harbor (new in this fork)

Beyond managing distributions themselves, Harbor manages what is
*inside* a distribution — **directly from each distribution's card** on
the main screen (apps, files, cleanup, users & permissions, monitoring,
diagnostics buttons on the card open that feature preselected to that
distribution; the card also shows whether the Harbor agent is installed
there). The features are: apps/packages (apt, dnf, pacman, zypper, apk,
snap, flatpak — preview before install/remove/update, essential packages
protected), a file browser (copy/move/rename/compress, trash with undo,
duplicates, preview/edit, drag-and-drop from Windows Explorer), cleanup
(cache/logs/temp/trash with preview, VHDX size + compact), users & groups
(with the equivalent shell command shown before confirming), monitoring
(processes, services, ports, startup, cron, environment) and a sanitized
diagnostics export.

Harbor works through a small helper, **harbor-agent**, that runs inside the
distribution over stdin/stdout and opens no network ports. On first use the
app asks before installing it (single file at
`~/.local/share/wsl-harbor/harbor-agent`, removable from the Harbor page)
and asks before starting a stopped distribution. System-changing actions
always show a confirmation first; root is used only for the actions that
need it, after that confirmation.

![WSL Harbor Harbor page](docs/screenshots/harbor-demo-en.png)

*Screenshot: demo/mock data only - not a real machine (labelled in the
image). Captured from the current frontend with a mocked backend; see
`scripts/demo-screenshot/`. Arabic RTL:
[harbor-demo-ar.png](docs/screenshots/harbor-demo-ar.png).*

## Features

- **Dashboard** - View all distributions with real-time status, CPU, memory, and disk usage
- **Quick Actions** - Terminal, file explorer, IDE, restart, export, clone
- **Install from Anywhere** - Microsoft Store, Docker/Podman images, LXC catalog, custom URLs
- **Backup & Restore** - Export, import, and clone distributions
- **Custom Actions** - Define reusable commands with variable substitution
- **WSL Settings** - Edit `.wslconfig` and `wsl.conf` from a visual interface
- **Themes** - Dark, light, and custom themes with live preview
- **System Tray** - Minimize to tray for quick access
- **Disk Mounting** - Mount VHD files and physical disks into WSL

See the [User Guide](docs/USER-GUIDE.md) for detailed features and screenshots
(demo data).

## Language Support

Inherited from upstream: English, Arabic (العربية, RTL), Chinese
(Simplified/Traditional), French, German, Hindi, Japanese, Korean, Polish,
Portuguese (Brazil), Russian, Spanish and Turkish. The app detects your
system language, or you can switch manually in settings.
[Open an issue](https://github.com/aboudeif/wsl-harbor/issues) to request a
language.

## Download

Latest release: **v1.0.3** - Windows x64 and ARM64 installers (NSIS `.exe`
and MSI) plus `SHA256SUMS` on the
[GitHub Releases](https://github.com/aboudeif/wsl-harbor/releases) page.

- Windows x64 (most PCs), NSIS: [WSL.Harbor_1.0.3_x64-setup.exe](https://github.com/aboudeif/wsl-harbor/releases/download/v1.0.3/WSL.Harbor_1.0.3_x64-setup.exe)
- Windows x64 (most PCs), MSI: [WSL.Harbor_1.0.3_x64_en-US.msi](https://github.com/aboudeif/wsl-harbor/releases/download/v1.0.3/WSL.Harbor_1.0.3_x64_en-US.msi)
- Windows ARM64, NSIS: [WSL.Harbor_1.0.3_arm64-setup.exe](https://github.com/aboudeif/wsl-harbor/releases/download/v1.0.3/WSL.Harbor_1.0.3_arm64-setup.exe)
- Windows ARM64, MSI: [WSL.Harbor_1.0.3_arm64_en-US.msi](https://github.com/aboudeif/wsl-harbor/releases/download/v1.0.3/WSL.Harbor_1.0.3_arm64_en-US.msi)
- Checksums: [SHA256SUMS](https://github.com/aboudeif/wsl-harbor/releases/download/v1.0.3/SHA256SUMS)

### Windows Defender / SmartScreen warnings (please read)

The installers are **unsigned** for now (free open-source code signing via
SignPath Foundation is being applied for - see
[docs/CODE_SIGNING.md](docs/CODE_SIGNING.md)), so Windows SmartScreen may
warn on first run, and Microsoft Defender has flagged the v1.0.1 x64 NSIS
installer as a suspected trojan. We believe that is a false positive on a
new unsigned binary, but do not take our word for it - verify first:

1. Download only from the GitHub Releases page above, and download
   `SHA256SUMS` from the same release.
2. Verify the installer's SHA-256 matches `SHA256SUMS` before running it,
   for example in PowerShell:
   `Get-FileHash .\WSL.Harbor_1.0.3_x64-setup.exe -Algorithm SHA256`
   If the hash does **not** match, delete the file and do not install it.
3. If Defender blocks the NSIS `.exe`, try the **MSI installer** for your
   architecture instead (links above) - it is a different binary and may
   not be flagged. Verify its hash the same way.
4. Only if the SHA-256 matches `SHA256SUMS` exactly and you downloaded
   from this repository may you restore/allow the file from
   **Windows Security -> Virus & threat protection -> Protection
   history**. Please also report the exact detection name shown there
   (it looks like `Trojan:Win32/...`) in an issue, so we can submit it to
   Microsoft as a false positive - see
   [docs/microsoft-false-positive-submission.md](docs/microsoft-false-positive-submission.md).
5. **Never disable Microsoft Defender, and never add Defender exclusions,
   to install WSL Harbor.** No legitimate installer needs that.

## Build from source

**Prerequisites:** [Node.js](https://nodejs.org/) 26 (Node 24 remains a tested
fallback), [Rust](https://rustup.rs/), Windows (not WSL)

```bash
git clone https://github.com/aboudeif/wsl-harbor.git
cd wsl-harbor
npm install
bash scripts/build-harbor-agent.sh   # musl agent binaries into src-tauri/resources
npm run tauri dev
```

## Documentation

- [User Guide](docs/USER-GUIDE.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Privacy Policy](docs/PRIVACY.md) - no telemetry, no accounts
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Code Signing Policy](docs/CODE_SIGNING.md)
- [Changelog](CHANGELOG.md) - includes pre-fork upstream history
- [Credits](CREDITS.md) / [NOTICE](NOTICE) / [TRADEMARK](TRADEMARK) /
  [Third-Party Notices](THIRD_PARTY_NOTICES.md) /
  [Legal Compliance Audit](docs/LEGAL_COMPLIANCE.md)

## Development

```
wsl-harbor/
├── src/                    # React frontend
├── src-tauri/              # Rust backend (Tauri commands, WSL logic, Harbor host)
├── crates/wsl-core/        # Shared WSL parsing library
└── crates/harbor-agent/    # In-distro Harbor agent (JSON-lines, no ports)
```

```bash
npm run tauri dev       # Development mode
npm run tauri build     # Production build
npm run test:run        # Unit tests
npm run test:e2e:dev    # E2E tests (mock mode)
```

## License

GNU General Public License v3.0 only (GPL-3.0-only) - see [LICENSE](LICENSE).
WSL Harbor is free and open source; derivative works must remain open source
under GPL-3.0 and provide source with any distribution. Original WSL UI code
remains copyright Octasoft Ltd and its contributors (see [NOTICE](NOTICE));
fork changes are copyright Abdullah (aboudeif) and contributors.
