/**
 * Demo-screenshot harness ONLY: renders HarborPage in a plain browser with
 * a mocked Tauri invoke returning clearly-labelled demo data, so
 * docs/screenshots/harbor-demo.png can be captured without Windows/WSL.
 * Not part of the app bundle (vite build inputs are index/popup only).
 */
import React from "react";
import ReactDOM from "react-dom/client";
import { HarborPage } from "../../src/components/harbor/HarborPage";
import { useDistroStore } from "../../src/store/distroStore";
import { ThemeProvider } from "../../src/themes";
import "../../src/i18n";
import "../../src/index.css";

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
  invoke: async (command: string, args?: { request?: { method: string } }) => {
    if (command === "harbor_agent_status") {
      return { distro: "Ubuntu", installed: true, compatible: true, updateAvailable: false };
    }
    return { ok: true, result: demoResult(args?.request?.method ?? "") };
  },
  transformCallback: (callback: unknown) => callback,
};

useDistroStore.setState({
  distributions: [
    { name: "Ubuntu", state: "Running", version: 2, isDefault: true },
    { name: "Debian", state: "Stopped", version: 2, isDefault: false },
  ] as never,
});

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
          DEMO DATA — MOCK SCREENSHOT, NOT A REAL MACHINE
        </div>
        <HarborPage onBack={() => undefined} />
      </div>
    </ThemeProvider>
  </React.StrictMode>,
);
