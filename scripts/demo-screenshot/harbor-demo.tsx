/**
 * Demo-screenshot harness ONLY: renders the current WSL Harbor UI in a
 * plain browser with a mocked Tauri invoke returning clearly-labelled
 * demo data, so docs/screenshots/*.png can be captured without
 * Windows/WSL. Not part of the app bundle (vite build inputs are
 * index/popup only).
 *
 * Query params: ?lang=ar|en&view=main|harbor
 *   main   — header (Harbor anchor logo) + distro cards with the Harbor
 *            feature actions on each card.
 *   harbor — Harbor page preselected to the demo distro.
 *
 * Copyright (C) 2026 Abdullah (aboudeif) and WSL Harbor contributors.
 * Licensed under GPL-3.0-only; see the LICENSE file at the repo root.
 */
import React from "react";
import ReactDOM from "react-dom/client";
import { Header } from "../../src/components/Header";
import { DistroList } from "../../src/components/DistroList";
import { HarborPage } from "../../src/components/harbor/HarborPage";
import { useDistroStore } from "../../src/store/distroStore";
import { ThemeProvider } from "../../src/themes";
import i18n, { loadLanguage } from "../../src/i18n";
import "../../src/index.css";
import pkg from "../../package.json";

const params = new URLSearchParams(window.location.search);
const lang = params.get("lang") === "ar" ? "ar" : "en";
const view = params.get("view") === "harbor" ? "harbor" : "main";

const demoDistros = [
  {
    name: "Ubuntu",
    state: "Running",
    version: 2,
    isDefault: true,
    osInfo: "Ubuntu 24.04 LTS (demo)",
    diskSize: 18_500_000_000,
    metadata: { installSource: "store" },
  },
  {
    name: "Debian",
    state: "Stopped",
    version: 2,
    isDefault: false,
    osInfo: "Debian 12 (demo)",
    diskSize: 6_200_000_000,
    metadata: { installSource: "download" },
  },
];

const demoPackages = [
  { name: "vim", manager: "apt", description: "Vi IMproved - enhanced vi editor (demo)", installed: true, installedVersion: "2:9.1.0", sizeBytes: 4_200_000 },
  { name: "htop", manager: "apt", description: "Interactive process viewer (demo)", installed: true, installedVersion: "3.3.0", availableVersion: "3.4.0", updateAvailable: true, sizeBytes: 380_000 },
  { name: "git", manager: "apt", description: "Fast, scalable, distributed revision control (demo)", installed: true, installedVersion: "2.43.0", sizeBytes: 18_000_000 },
  { name: "systemd", manager: "apt", description: "System and service manager (demo)", installed: true, installedVersion: "255.4", essential: true, sizeBytes: 12_000_000 },
  { name: "neofetch", manager: "apt", description: "Shows Linux system information (demo)", installed: false, availableVersion: "7.1.0" },
];

function demoResult(method: string): unknown {
  switch (method) {
    case "system.info":
      return {
        osName: "Ubuntu 24.04 LTS (demo)",
        osVersion: "24.04",
        currentUser: "demo-user",
        homeDir: "/home/demo-user",
        managers: [
          { id: "apt", available: true, version: "apt 2.7.14" },
          { id: "snap", available: true },
          { id: "flatpak", available: false },
        ],
      };
    case "packages.list":
    case "packages.search":
      return { packages: demoPackages, total: demoPackages.length };
    case "packages.sources":
      return {
        sources: [
          { id: "demo-main", name: "Ubuntu noble main (demo)", uri: "http://archive.ubuntu.com/ubuntu", kind: "deb", enabled: true },
          { id: "demo-updates", name: "Ubuntu noble-updates (demo)", uri: "http://archive.ubuntu.com/ubuntu", kind: "deb", enabled: true },
        ],
      };
    default:
      return { ok: true };
  }
}

(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  invoke: async (
    command: string,
    args?: { distro?: string; request?: { method: string } },
  ) => {
    switch (command) {
      case "harbor_agent_status":
        return {
          distro: args?.distro ?? "Ubuntu",
          installed: true,
          compatible: true,
          updateAvailable: false,
        };
      case "harbor_agent_request":
        return { ok: true, result: demoResult(args?.request?.method ?? "") };
      case "list_distributions":
        return demoDistros;
      case "get_custom_actions":
        return [];
      case "plugin:app|version":
        return pkg.version;
      case "get_system_distro_info":
      case "get_wsl_ip":
        return null;
      default:
        return null;
    }
  },
  transformCallback: (callback: unknown) => callback,
};

useDistroStore.setState({
  distributions: demoDistros as never,
  isLoading: false,
});

async function render() {
  await loadLanguage(lang);
  await i18n.changeLanguage(lang);
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";

  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <ThemeProvider>
        <div className="flex h-screen flex-col">
          <div
            style={{
              background: "#b45309",
              color: "#fff",
              textAlign: "center",
              fontWeight: 700,
              padding: "6px 0",
              letterSpacing: "0.08em",
            }}
          >
            {lang === "ar"
              ? "بيانات تجريبية (ديمو) — لقطة شاشة توضيحية، مش جهاز حقيقي"
              : "DEMO DATA — MOCK SCREENSHOT, NOT A REAL MACHINE"}
          </div>
          <Header onOpenSettings={() => undefined} onOpenHarbor={() => undefined} />
          {view === "harbor" ? (
            <HarborPage
              onBack={() => undefined}
              initialDistro="Ubuntu"
              initialTab="apps"
            />
          ) : (
            <main className="flex-1 overflow-auto px-6 pb-4">
              <DistroList onOpenHarborFeature={() => undefined} />
            </main>
          )}
        </div>
      </ThemeProvider>
    </React.StrictMode>,
  );
}

void render();
