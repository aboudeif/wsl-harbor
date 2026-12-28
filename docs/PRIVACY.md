# WSL Harbor Privacy Policy

**Last updated:** 2026-12-28

## Overview

WSL Harbor is a desktop application for managing Windows Subsystem for Linux
(WSL) distributions. It is a fork of WSL UI by Octasoft Ltd (see NOTICE).

## No telemetry, no analytics, no accounts

WSL Harbor collects **no analytics and no telemetry**. The optional Aptabase
analytics integration present in the upstream project has been removed in
this fork, and there is no update check against upstream (Octasoft) or any
other server. No account or registration is required, and nothing about you
or your distributions is sent to the maintainers.

## Local storage

Preferences are stored locally on your device only (Windows:
`%LOCALAPPDATA%\wsl-harbor\`), including application settings, custom action
configurations and window state. You can delete that folder at any time to
remove all stored preferences. (Installs migrated from upstream WSL UI may
also have a legacy `%LOCALAPPDATA%\wsl-ui\` folder.)

## Network access (user-initiated only)

WSL Harbor accesses the network only when you ask it to, for example:

- Installing distributions from Docker Hub / Podman / LXC catalogs or a
  custom rootfs URL you specify
- Installing from the Microsoft Store (handled by Microsoft)
- Triggering Windows' built-in WSL update mechanism

These requests go directly to the relevant service (Microsoft, Docker Hub,
or URLs you provide); WSL Harbor does not proxy or intercept them.

## Permissions

- **Full trust (runFullTrust)** - required to execute WSL commands and access
  WSL filesystems
- **File system access** - to import/export distributions and browse WSL files

## Contact

- GitHub Issues: https://github.com/aboudeif/wsl-harbor/issues

## Source

WSL Harbor is free and open source software under GPL-3.0-only:
https://github.com/aboudeif/wsl-harbor
