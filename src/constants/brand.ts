/**
 * WSL Harbor brand configuration (Technical Requirements §6).
 *
 * Single source of truth for the product name, logo and every external
 * link the UI opens. Components must import from here instead of
 * hardcoding names/URLs.
 *
 * Copyright (C) 2026 Abdullah (aboudeif) and WSL Harbor contributors.
 * Licensed under GPL-3.0-only; see the LICENSE file at the repo root.
 */

export const APP_BRAND = {
  name: "WSL Harbor",
  /** Anchor logo shipped in public/ (same artwork as the app/installer icon). */
  logoPath: "/logo.svg",
  repoUrl: "https://github.com/aboudeif/wsl-harbor",
  issuesUrl: "https://github.com/aboudeif/wsl-harbor/issues",
  licenseUrl: "https://github.com/aboudeif/wsl-harbor/blob/main/LICENSE",
  noticeUrl: "https://github.com/aboudeif/wsl-harbor/blob/main/NOTICE",
  troubleshootingUrl:
    "https://github.com/aboudeif/wsl-harbor/blob/main/docs/TROUBLESHOOTING.md",
  userGuideUrl:
    "https://github.com/aboudeif/wsl-harbor/blob/main/docs/USER-GUIDE.md",
  languageRequestUrl:
    "https://github.com/aboudeif/wsl-harbor/issues/new?template=language-request.yml",
  microsoftWslDocsUrl: "https://learn.microsoft.com/windows/wsl/",
} as const;

/**
 * DESIGNATED ATTRIBUTION ONLY.
 *
 * WSL Harbor is a GPL-3.0 fork; the upstream name/author may be mentioned
 * solely to give credit (About page, README, NOTICE, CREDITS, TRADEMARK)
 * and must never brand the UI, installer or screenshots. The branding
 * guard test (src/branding.test.ts) allowlists this block and the
 * `about.attribution*` i18n strings, and fails on any other occurrence
 * of the upstream name/logo in UI surfaces.
 */
export const UPSTREAM_ATTRIBUTION = {
  name: "WSL UI",
  author: "Octasoft Ltd",
  repoUrl: "https://github.com/octasoft-ltd/wsl-ui",
} as const;
