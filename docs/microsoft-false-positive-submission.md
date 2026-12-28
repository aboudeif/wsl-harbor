# Microsoft Defender false-positive submission (ready to send)

Use this when Microsoft Defender blocks a WSL Harbor installer. Submit
**each flagged file separately** (x64 NSIS, x64 MSI, ARM64 NSIS, ARM64 MSI
are different binaries and are scored separately). Only the maintainer can
submit, because the portal requires signing in with a Microsoft account.

## What Defender showed for v1.0.1 (recorded 2026-12-28)

From the maintainer's Protection history screenshot:

- **Threat quarantined**, severity **Severe**, category **Trojan**
- Details: "This program is dangerous and executes commands from an
  attacker"
- Affected file: `WSL.Harbor_1.0.1_x64-setup (1).exe` (a second download
  of the v1.0.1 x64 NSIS installer; SHA-256 of the release file:
  `bd0f10162045b54a800ba9b8b5aa61a9d83937fc4545bf558bea2b96b4f2da73`)
- **No exact `Trojan:Win32/...` detection name was shown** in that view.

## Before submitting: get the exact detection name if it appears

Microsoft's form asks for the **exact detection name**, for example
`Trojan:Win32/<something>!ml`, when Defender shows one. On the affected
Windows machine, expand the Protection history entry (click the entry /
"See details" / the expand arrow) and check whether a detection name
appears in the expanded details. If it does, copy it exactly into the
submission. If no name appears anywhere, submit anyway and state in the
notes that Defender showed only "Threat quarantined / Severe / Category:
Trojan" with the details text above and no `Trojan:Win32/...` name.

1. Open **Windows Security → Virus & threat protection → Protection
   history**.
2. Open the entry for the blocked WSL Harbor installer.
3. Copy the exact detection name (it looks like `Trojan:Win32/...`),
   the affected file name/path, and, if shown, the Defender security
   intelligence (definitions) version from **Virus & threat protection
   settings → About** (or `Get-MpComputerStatus` in PowerShell:
   `AntivirusSignatureVersion`).
4. Do **not** restore/allow the file just to obtain a sample. Download
   the identical file again from the GitHub release (or use the copy
   already downloaded) and confirm its SHA-256 matches `SHA256SUMS`
   before uploading it to Microsoft.

## Where to submit

1. Go to <https://www.microsoft.com/wdsi/filesubmission> and sign in with
   a Microsoft account (sign-in is required; it lets you track the case).
2. Choose the option that the file was **incorrectly detected as
   malware**, and identify yourself as the **software developer** (the
   developer queue handles false positives on distributed binaries).
3. Upload the exact flagged installer file.
4. Fill in the fields below and paste the ready-made notes text.
5. Save the **submission ID** and track the result at
   <https://www.microsoft.com/wdsi/submissionhistory>. After Microsoft
   confirms a false positive and updates definitions, update Defender on
   the affected machine and re-scan a freshly downloaded copy.

## Field values

| Field | Value |
| --- | --- |
| Product | Microsoft Defender Antivirus |
| Submission type | File incorrectly detected as malware |
| Submitter | Software developer (maintainer of WSL Harbor) |
| Detection name | `<EXACT_DETECTION_NAME — expand the Protection history entry and copy it if shown, e.g. Trojan:Win32/...; if none is shown, write: not shown, only 'Threat quarantined / Severe / Category: Trojan'>` |
| File name | `<flagged installer file name>` |
| SHA-256 | `<hash of the flagged file, from the table below>` |
| Defender security intelligence version | `<from the affected machine, if available>` |

## Hashes

v1.0.1 x64 NSIS installer that was blocked by Defender:

- `WSL.Harbor_1.0.1_x64-setup.exe`
  SHA-256: `bd0f10162045b54a800ba9b8b5aa61a9d83937fc4545bf558bea2b96b4f2da73`

v1.0.2 installers (from the published `SHA256SUMS` of the v1.0.2
release, verified by re-downloading and hashing each file):

- `WSL.Harbor_1.0.2_x64-setup.exe`
  SHA-256: `7ada76e33fc59a298afd55772b6281a8aed7c8ebb5b334bc1a76a32f41eb7936`
- `WSL.Harbor_1.0.2_x64_en-US.msi`
  SHA-256: `bc1665ef17687c2e2d801201fd668593a0ab0b22bc68b8a1525c31f1a2a22888`
- `WSL.Harbor_1.0.2_arm64-setup.exe`
  SHA-256: `31eaa8a6db98eda23996283aaa4468d38eb4b824cf05c2f95dd6d6a1fee2f0b3`
- `WSL.Harbor_1.0.2_arm64_en-US.msi`
  SHA-256: `bc486ad8a84c9965515ae3bd55baead03a8767bf185960eac12768d10cf4b72d`

## Ready-made notes text (copy/paste, fill the two placeholders)

```text
I am the maintainer/developer of WSL Harbor, a free and open-source
(GPL-3.0-only) Windows desktop application for managing Windows Subsystem
for Linux (WSL) distributions, apps and files. I believe this file was
incorrectly detected as malware (false positive).

Detection name reported by Microsoft Defender: <EXACT_DETECTION_NAME, or
"not shown - Protection history showed only: Threat quarantined, Severe,
Category: Trojan, Details: 'This program is dangerous and executes
commands from an attacker'">
File: <FILE_NAME>
SHA-256: <SHA256>

Project: https://github.com/aboudeif/wsl-harbor
Release: https://github.com/aboudeif/wsl-harbor/releases
Source code is fully public. The installers are built by GitHub Actions
from a version tag in that repository (see .github/workflows/release.yml)
and published with a SHA256SUMS file; the hash above matches the
published SHA256SUMS for this release.

WSL Harbor is a fork of WSL UI by Octasoft Ltd (GPL-3.0), rebranded, with
telemetry and the upstream update channel removed. It has no telemetry,
no accounts, and does not transfer user data to any server.

The installer bundles a small static Linux (musl) helper binary,
harbor-agent, as a resource file. It is not a Windows executable and does
not run on Windows: after explicit user consent inside the app, it is
copied into a WSL distribution where it communicates over stdin/stdout
and opens no network ports. Its source is in crates/harbor-agent in the
repository above.

The installers are currently unsigned (we are applying for free
open-source code signing via SignPath Foundation; see
docs/CODE_SIGNING.md in the repository), which I understand makes
heuristic false positives more likely. Please re-analyze this file and
remove the detection if it is confirmed clean. Thank you.
```

## After Microsoft replies

- If confirmed as a false positive: update Defender definitions on the
  affected machine, download the installer again from GitHub, verify
  SHA-256 against `SHA256SUMS`, and scan/install normally. Note the
  submission ID and outcome in the release notes or changelog.
- If still detected after definitions update: reply through the
  developer contact form on the submission result page, quoting the
  submission ID, detection name and hashes.
- Repeat per release if a new build is flagged; each new unsigned binary
  can be scored again until code signing is in place.
