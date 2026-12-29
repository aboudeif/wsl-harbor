/**
 * Branding guard (regression test for the v1.0.3 rebrand fix).
 *
 * The fork originally renamed the app/installer icons but missed the
 * inherited inline-SVG logo and product name inside the UI (header,
 * About, help, rating prompt, locales, screenshots). This test fails if
 * the upstream name/logo ever returns to a UI surface.
 *
 * Allowlist (designated attribution only — nominative credit, never
 * branding):
 *  - the UPSTREAM_ATTRIBUTION block in src/constants/brand.ts, and
 *  - i18n strings whose key path contains "attribution"
 *    (the About-page credit line).
 * Internal migration identifiers such as the "wsl-ui-language"
 * localStorage key are not user-visible branding and are intentionally
 * not matched (renaming them would lose existing users' settings).
 *
 * Copyright (C) 2026 Abdullah (aboudeif) and WSL Harbor contributors.
 * Licensed under GPL-3.0-only; see the LICENSE file at the repo root.
 */
import { describe, expect, it } from "vitest";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = join(__dirname, "..");

const FORBIDDEN: { label: string; pattern: RegExp }[] = [
  { label: "upstream product name", pattern: /\bWSL\s?UI\b/i },
  { label: "upstream company name", pattern: /octasoft/i },
  { label: "upstream logo asset", pattern: /octasoft-logo/i },
  // Path signature of the inherited orange terminal-prompt logo SVG.
  { label: "inherited inline logo SVG", pattern: /M128 179|M35 45 L55 60/ },
];

function walk(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) {
      if (entry === "node_modules" || entry === "e2e") continue;
      walk(path, out);
    } else {
      out.push(path);
    }
  }
  return out;
}

function stripAllowlisted(relPath: string, content: string): string {
  if (relPath === "src/constants/brand.ts") {
    // Remove the designated attribution block before scanning.
    return content.replace(
      /export const UPSTREAM_ATTRIBUTION = \{[\s\S]*?\} as const;/,
      "",
    );
  }
  return content;
}

/** For locale JSON, only attribution-keyed strings may name upstream. */
function scanLocaleJson(relPath: string, content: string): string[] {
  const hits: string[] = [];
  const visit = (value: unknown, keyPath: string) => {
    if (typeof value === "string") {
      if (keyPath.toLowerCase().includes("attribution")) return;
      for (const { label, pattern } of FORBIDDEN) {
        if (pattern.test(value)) {
          hits.push(`${relPath} :: ${keyPath} (${label}): ${value}`);
        }
      }
    } else if (value && typeof value === "object") {
      for (const [key, child] of Object.entries(value)) {
        visit(child, keyPath ? `${keyPath}.${key}` : key);
      }
    }
  };
  visit(JSON.parse(content), "");
  return hits;
}

describe("branding guard", () => {
  it("no upstream name/logo in UI surfaces (attribution allowlist only)", () => {
    const files = [
      ...walk(join(ROOT, "src")).filter(
        (f) =>
          /\.(ts|tsx|json|css|html)$/.test(f) &&
          !/\.test\.(ts|tsx)$/.test(f),
      ),
      join(ROOT, "index.html"),
      join(ROOT, "popup.html"),
    ];
    const hits: string[] = [];
    for (const file of files) {
      const relPath = relative(ROOT, file).split("\\").join("/");
      const content = readFileSync(file, "utf-8");
      if (relPath.startsWith("src/i18n/locales/") && relPath.endsWith(".json")) {
        hits.push(...scanLocaleJson(relPath, content));
        continue;
      }
      const scanned = stripAllowlisted(relPath, content);
      for (const { label, pattern } of FORBIDDEN) {
        const match = scanned.match(pattern);
        if (match) hits.push(`${relPath} (${label}): ${match[0]}`);
      }
    }
    expect(hits).toEqual([]);
  });

  it("no inherited upstream-named media in docs/", () => {
    const media = walk(join(ROOT, "docs")).map((f) =>
      relative(ROOT, f).split("\\").join("/"),
    );
    const bad = media.filter((f) => /wsl-?ui|octasoft/i.test(f));
    expect(bad).toEqual([]);
  });

  it("screenshots referenced from README exist", () => {
    const readme = readFileSync(join(ROOT, "README.md"), "utf-8");
    const refs = [...readme.matchAll(/\((docs\/screenshots\/[^)]+)\)/g)].map(
      (m) => m[1],
    );
    expect(refs.length).toBeGreaterThan(0);
    for (const ref of refs) {
      expect(existsSync(join(ROOT, ref)), ref).toBe(true);
    }
  });
});
