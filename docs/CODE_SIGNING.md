# Code signing policy and signing plan

## Current status (honest)

WSL Harbor installers are currently **unsigned**. Windows SmartScreen may
warn on first run, and Microsoft Defender may occasionally flag a new,
unsigned installer as a false positive (this happened with the v1.0.1 x64
NSIS installer). Until signing is in place:

- Download only from this repository's GitHub Releases page.
- Verify every download against the `SHA256SUMS` file published with the
  release before installing.
- Never disable Microsoft Defender or add exclusions to install WSL Harbor.
  If Defender blocks a file whose SHA-256 matches `SHA256SUMS`, see the
  guidance in the README ("Windows Defender / SmartScreen warnings") and
  [microsoft-false-positive-submission.md](microsoft-false-positive-submission.md).

## Code signing policy

This section is the project's code signing policy. It becomes fully active
once a signing certificate is granted; until then it describes the rules
that already govern releases.

- **What gets signed:** only the Windows installers (NSIS `.exe` and MSI,
  x64 and ARM64) built by this repository's GitHub Actions release workflow
  from a version tag in this repository. Nothing built on a personal
  machine is ever published or signed.
- **Team roles:**
  - Authors (trusted to modify the source without additional review):
    Abdullah ([@aboudeif](https://github.com/aboudeif)), the maintainer.
  - Reviewers: every change proposed by a non-committer (pull request) is
    reviewed by the maintainer before merging.
  - Approvers: Abdullah ([@aboudeif](https://github.com/aboudeif)) approves
    every signing request / release personally.
- **Security practices:** multi-factor authentication (MFA) is required for
  the maintainer's GitHub account and will be required for the SignPath
  account. Release builds run only on GitHub-hosted runners from the
  public source in this repository.
- **Privacy policy:** this program will not transfer any information to
  other networked systems unless specifically requested by the user or the
  person installing or operating it. WSL Harbor has no telemetry and no
  accounts; see [PRIVACY.md](PRIVACY.md).
- **Attribution (to be published when signing is active):** "Free code
  signing provided by SignPath.io, certificate by SignPath Foundation".
  This sentence is not claimed yet, because no certificate has been
  granted at the time of writing. When it is, this page and the README
  download section will carry it verbatim, and the publisher shown by
  Windows will be **SignPath Foundation** (the certificate is issued to
  the Foundation, not to the maintainer).

## Plan: apply to SignPath Foundation (free for open source)

[SignPath Foundation](https://signpath.org/terms.html) provides free code
signing for qualifying open-source projects. The maintainer (Abdullah)
needs to submit the application personally, because it is tied to his
identity and accounts:

1. **Turn on MFA** for the GitHub account `aboudeif` (required by
   SignPath for every team member, on GitHub and on SignPath).
2. **Apply** at <https://signpath.org/apply.html> ("Apply for a free
   SignPath.io subscription"). Ready-made answers:
   - Project name: `WSL Harbor`
   - Repository: `https://github.com/aboudeif/wsl-harbor` (public)
   - License: `GPL-3.0-only` (OSI-approved, no commercial dual licensing,
     no proprietary components; system libraries only)
   - Download / release page:
     `https://github.com/aboudeif/wsl-harbor/releases`
   - Description: "WSL Harbor is a free and open-source Windows desktop
     app for managing Windows Subsystem for Linux (WSL) distributions,
     apps and files, in Arabic (RTL) and English. It is a fork of WSL UI
     by Octasoft Ltd under GPL-3.0-only, rebranded, with telemetry and the
     upstream update channel removed. Releases are Windows x64/ARM64
     NSIS/MSI installers built by GitHub Actions from this repository,
     published with SHA256SUMS. The app has no telemetry and no accounts.
     A small static musl helper (harbor-agent) is bundled in the installer
     and is installed inside a distribution only with explicit user
     consent; it opens no network ports."
   - Code signing policy: link to this file
     (`https://github.com/aboudeif/wsl-harbor/blob/main/docs/CODE_SIGNING.md`).
3. **Declare the fork honestly.** SignPath's conditions for signing a
   modified version of upstream software require that the upstream project
   publishes signed builds, that the fork is visible (for example via
   GitHub's fork feature), that release branches are based on upstream
   branches that are usually signed, and that all changes are reviewed.
   WSL Harbor is openly documented as a fork of WSL UI (README, NOTICE,
   TRADEMARK) and upstream publishes signed MSIX builds, but this
   repository is not currently a GitHub "fork" of
   `octasoft-ltd/wsl-ui` (it was created as a standalone repository to
   carry the new name/branding). State this in the application and ask
   whether it is acceptable, or what they need (for example additional
   provenance evidence). Do not hide it.
4. **Expect a reputation check.** SignPath may decline projects without
   enough verifiable public reputation (users, references, activity).
   That is their decision and not a judgement on code quality; if
   declined, keep shipping unsigned with `SHA256SUMS`, submit each
   flagged release to Microsoft as a false positive (see
   [microsoft-false-positive-submission.md](microsoft-false-positive-submission.md)),
   and re-apply after the project has more public usage/references.
5. **After approval:** create the SignPath organization/project, install
   the SignPath GitHub app on this repository, configure GitHub as the
   trusted build system, and define artifact configurations for the NSIS
   and MSI installers with file-metadata restrictions (product name
   `WSL Harbor`, product version matching the release version — the
   bundle metadata in `src-tauri/tauri.conf.json` already sets publisher,
   copyright, short/long description). Add the CI user's API token as the
   `SIGNPATH_API_TOKEN` GitHub Actions secret (never in the repo), then
   extend `.github/workflows/release.yml` to submit the built installers
   with `signpath/github-action-submit-signing-request`, wait for the
   maintainer's manual approval of each release (required by SignPath),
   and publish the signed artifacts with fresh `SHA256SUMS`.
6. **Verify and announce:** check the signature on a clean Windows
   machine (file Properties → Digital Signatures, publisher
   "SignPath Foundation"), then update this page and the README with the
   attribution sentence above.

## Alternatives if SignPath declines

- A paid OV/EV Authenticode certificate from a public CA (identity
  validation and a hardware token / cloud HSM are required; cost is the
  maintainer's decision).
- Microsoft Azure Artifact Signing (eligibility and regional/identity
  requirements must be checked before relying on it).
- In all cases, keep publishing `SHA256SUMS` and keep submitting false
  positives to Microsoft; signing reduces warnings over time but a brand
  new signed file can still be flagged until it builds reputation.
