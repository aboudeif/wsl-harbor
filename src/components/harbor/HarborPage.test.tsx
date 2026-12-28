import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { HarborPage } from "./HarborPage";
import { useDistroStore } from "../../store/distroStore";
import { setHarborAllowStart } from "../../services/harborService";

const mockInvoke = vi.mocked(invoke);

function agent(handler: (method: string, params: Record<string, unknown>) => unknown) {
  mockInvoke.mockImplementation(async (command: string, args?: unknown) => {
    if (command === "harbor_agent_status") {
      return { distro: "Ubuntu", installed: true, compatible: true, updateAvailable: false };
    }
    if (command === "harbor_agent_install") {
      return { distro: "Ubuntu", installed: true };
    }
    const { request } = args as { request: { method: string; params: Record<string, unknown> } };
    return handler(request.method, request.params);
  });
}

describe("HarborPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setHarborAllowStart("Ubuntu", false);
    useDistroStore.setState({
      distributions: [
        { name: "Ubuntu", state: "Running", version: 2, isDefault: true },
      ],
    });
  });

  it("shows an honest unavailable state (no fake data) when the backend is absent", async () => {
    mockInvoke.mockRejectedValue(new Error("Command harbor_agent_request not found"));
    render(<HarborPage onBack={vi.fn()} />);
    expect(await screen.findByTestId("harbor-unavailable")).toBeInTheDocument();
    expect(screen.getByText(/Nothing here is simulated/)).toBeInTheDocument();
    // Tabs still exist, but no invented packages are shown.
    expect(screen.getByTestId("harbor-tab-files")).toBeInTheDocument();
    expect(screen.queryByText("vim")).not.toBeInTheDocument();
  });

  it("lists packages, blocks essential removal, and previews before installing", async () => {
    const methods: string[] = [];
    agent((method) => {
      methods.push(method);
      switch (method) {
        case "system.info":
          return {
            osName: "Ubuntu",
            homeDir: "/home/user",
            managers: [{ id: "apt", available: true, version: "2.7" }],
          };
        case "packages.list":
          return {
            packages: [
              { name: "systemd", manager: "apt", installed: true, installedVersion: "255", essential: true },
              { name: "vim", manager: "apt", installed: false, availableVersion: "9.1", sizeBytes: 2048 },
            ],
          };
        case "packages.sources":
          return { sources: [{ id: "main", name: "Ubuntu main", uri: "http://archive.ubuntu.com/ubuntu", enabled: true }] };
        case "packages.preview":
          return {
            manager: "apt",
            action: "install",
            names: ["vim"],
            items: [{ name: "vim", version: "9.1", sizeBytes: 2048, action: "install" }],
            downloadBytes: 2048,
            installedBytesDelta: 4096,
            command: "sudo apt install vim",
          };
        default:
          return { ok: true };
      }
    });

    render(<HarborPage onBack={vi.fn()} />);
    expect(await screen.findByText("vim")).toBeInTheDocument();
    expect(screen.getByText(/Essential — removal blocked/)).toBeInTheDocument();
    expect(screen.getByText("Ubuntu main")).toBeInTheDocument();

    const removeButtons = screen.getAllByRole("button", { name: "Remove" });
    expect(removeButtons[0]).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "Install" }));
    expect(await screen.findByText("sudo apt install vim")).toBeInTheDocument();
    expect(methods).toContain("packages.preview");
    expect(methods).not.toContain("packages.apply");
  });

  it("browses files and measures folder sizes in the background", async () => {
    agent((method) => {
      switch (method) {
        case "system.info":
          return { homeDir: "/home/user", managers: [] };
        case "files.list":
          return {
            path: "/home/user",
            parent: "/home",
            entries: [
              { name: "projects", path: "/home/user/projects", kind: "directory" },
              { name: "notes.txt", path: "/home/user/notes.txt", kind: "file", sizeBytes: 12 },
            ],
          };
        case "files.folderSizes":
          return { sizes: [{ path: "/home/user/projects", sizeBytes: 1024 * 1024 }] };
        default:
          return { ok: true };
      }
    });

    render(<HarborPage onBack={vi.fn()} />);
    fireEvent.click(await screen.findByTestId("harbor-tab-files"));
    expect(await screen.findByText("notes.txt")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText("1.0 MB")).toBeInTheDocument());
  });

  it("asks before installing the agent on first use, then loads", async () => {
    let installed = false;
    const commands: string[] = [];
    mockInvoke.mockImplementation(async (command: string, args?: unknown) => {
      commands.push(command);
      if (command === "harbor_agent_status") {
        return { distro: "Ubuntu", installed, compatible: installed, updateAvailable: false };
      }
      if (command === "harbor_agent_install") {
        const { consent } = args as { consent: boolean };
        expect(consent).toBe(true);
        installed = true;
        return { distro: "Ubuntu", installed: true };
      }
      const { request } = args as { request: { method: string } };
      if (request.method === "system.info") return { homeDir: "/home/user", managers: [] };
      if (request.method === "packages.list") return { packages: [] };
      if (request.method === "packages.sources") return { sources: [] };
      return { ok: true };
    });
    render(<HarborPage onBack={vi.fn()} />);
    expect(await screen.findByTestId("harbor-install-prompt")).toBeInTheDocument();
    expect(screen.getByText(/Install the Harbor agent in Ubuntu/)).toBeInTheDocument();
    // Nothing was installed before the user agreed.
    expect(commands).not.toContain("harbor_agent_install");
    fireEvent.click(screen.getByRole("button", { name: "Install agent" }));
    await waitFor(() => expect(commands).toContain("harbor_agent_install"));
    await waitFor(() =>
      expect(screen.queryByTestId("harbor-install-prompt")).not.toBeInTheDocument(),
    );
  });

  it("asks before starting a stopped distro", async () => {
    let allowStartSeen = false;
    mockInvoke.mockImplementation(async (command: string, args?: unknown) => {
      const { allowStart } = (args ?? {}) as { allowStart?: boolean };
      if (command === "harbor_agent_status") {
        if (!allowStart) {
          throw '{"code":"distro_stopped","message":"Ubuntu is not running"}';
        }
        allowStartSeen = true;
        return { distro: "Ubuntu", installed: true, compatible: true, updateAvailable: false };
      }
      const { request } = args as { request: { method: string } };
      if (request.method === "system.info") return { homeDir: "/home/user", managers: [] };
      if (request.method === "packages.list") return { packages: [] };
      if (request.method === "packages.sources") return { sources: [] };
      return { ok: true };
    });
    render(<HarborPage onBack={vi.fn()} />);
    expect(await screen.findByTestId("harbor-start-prompt")).toBeInTheDocument();
    expect(allowStartSeen).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Start Ubuntu" }));
    await waitFor(() => expect(allowStartSeen).toBe(true));
    await waitFor(() =>
      expect(screen.queryByTestId("harbor-start-prompt")).not.toBeInTheDocument(),
    );
  });
});
