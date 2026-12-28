import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  HarborUnavailableError,
  formatHarborBytes,
  harborNeedsRoot,
  harborService,
  isHarborUnavailable,
  parseHarborError,
  sanitizeDiagnostics,
  setHarborAllowStart,
  unwrapHarborResult,
} from "./harborService";
import { isEssentialPackage } from "../constants/harbor";

const mockInvoke = vi.mocked(invoke);

describe("harborService contract", () => {
  beforeEach(() => vi.clearAllMocks());

  it("calls harbor_agent_request with distro, allowStart and request", async () => {
    mockInvoke.mockResolvedValue({ packages: [] });
    await harborService.listPackages("Ubuntu", "apt", { installedOnly: true });
    expect(mockInvoke).toHaveBeenCalledWith("harbor_agent_request", {
      distro: "Ubuntu",
      allowStart: false,
      request: {
        method: "packages.list",
        params: { manager: "apt", installedOnly: true, updatesOnly: false, limit: 200, offset: 0 },
      },
    });
  });

  it("attaches confirm + confirmRoot to root mutations, confirm only to per-user ones", async () => {
    mockInvoke.mockResolvedValue({ ok: true, result: { ok: true } });
    await harborService.applyPackages("Ubuntu", "apt", "install", ["vim"]);
    expect(mockInvoke).toHaveBeenLastCalledWith(
      "harbor_agent_request",
      expect.objectContaining({
        request: expect.objectContaining({ confirm: true, confirmRoot: true }),
      }),
    );
    await harborService.applyPackages("Ubuntu", "flatpak", "install", ["org.vim.Vim"]);
    const lastCall = mockInvoke.mock.calls[mockInvoke.mock.calls.length - 1]?.[1] as {
      request: Record<string, unknown>;
    };
    expect(lastCall.request.confirm).toBe(true);
    expect(lastCall.request.confirmRoot).toBeUndefined();
    await harborService.createUser("Ubuntu", {
      name: "dev", shell: "/bin/bash", groups: [], sudo: false,
    });
    expect(mockInvoke).toHaveBeenLastCalledWith(
      "harbor_agent_request",
      expect.objectContaining({
        request: expect.objectContaining({ confirm: true, confirmRoot: true }),
      }),
    );
    expect(harborNeedsRoot("cleanup.apply", { paths: ["/var/log"] })).toBe(true);
    expect(harborNeedsRoot("cleanup.apply", { paths: ["/home/u/.cache"] })).toBe(false);
    expect(harborNeedsRoot("files.list", {})).toBe(false);
  });

  it("passes allowStart only after the user consents to starting the distro", async () => {
    mockInvoke.mockResolvedValue({ installed: true });
    await harborService.agentStatus("Debian");
    expect(mockInvoke).toHaveBeenLastCalledWith("harbor_agent_status", {
      distro: "Debian",
      allowStart: false,
    });
    setHarborAllowStart("Debian", true);
    await harborService.agentStatus("Debian");
    expect(mockInvoke).toHaveBeenLastCalledWith("harbor_agent_status", {
      distro: "Debian",
      allowStart: true,
    });
    setHarborAllowStart("Debian", false);
  });

  it("installs the agent only with explicit consent flag", async () => {
    mockInvoke.mockResolvedValue({ installed: true });
    await harborService.installAgent("Ubuntu");
    expect(mockInvoke).toHaveBeenCalledWith("harbor_agent_install", {
      distro: "Ubuntu",
      consent: true,
      allowStart: false,
    });
  });

  it("parses structured host errors and branches on code", async () => {
    expect(parseHarborError('{"code":"distro_stopped","message":"stopped"}')).toEqual({
      code: "distro_stopped",
      message: "stopped",
    });
    expect(isHarborUnavailable('{"code":"agent_not_installed","message":"missing"}')).toBe(true);
    // A plain file-not-found from the agent is NOT "backend unavailable".
    expect(isHarborUnavailable('{"code":"not_found","message":"no such path"}')).toBe(false);
    mockInvoke.mockRejectedValue('{"code":"distro_stopped","message":"Ubuntu is not running"}');
    await expect(harborService.agentStatus("Ubuntu")).rejects.toMatchObject({
      code: "distro_stopped",
    });
  });

  it("unwraps ok envelopes and passes plain results through", () => {
    expect(unwrapHarborResult({ ok: true, result: { a: 1 } })).toEqual({ a: 1 });
    expect(unwrapHarborResult({ packages: [] })).toEqual({ packages: [] });
    expect(() => unwrapHarborResult({ ok: false, error: { code: "x", message: "boom" } })).toThrow("boom");
  });

  it("normalises a missing backend command to HarborUnavailableError", async () => {
    mockInvoke.mockRejectedValue(new Error("Command harbor_agent_request not found"));
    await expect(harborService.systemInfo("Ubuntu")).rejects.toBeInstanceOf(HarborUnavailableError);
    expect(isHarborUnavailable(new Error("unknown command"))).toBe(true);
    expect(isHarborUnavailable(new Error("permission denied"))).toBe(false);
  });

  it("keeps real agent errors distinct from unavailable", async () => {
    mockInvoke.mockRejectedValue(new Error("permission denied"));
    await expect(harborService.systemInfo("Ubuntu")).rejects.toThrow("permission denied");
    await expect(harborService.systemInfo("Ubuntu")).rejects.not.toBeInstanceOf(HarborUnavailableError);
  });
});

describe("sanitizeDiagnostics", () => {
  it("drops secrets, masks env values and home usernames", () => {
    const clean = sanitizeDiagnostics({
      os: "Ubuntu",
      password: "hunter2",
      apiToken: "abc",
      nested: { secretKey: "x", path: "/home/abdullah/project" },
      env: [{ name: "AWS_SECRET_ACCESS_KEY", value: "shh" }],
    }) as Record<string, unknown>;
    const text = JSON.stringify(clean);
    expect(text).not.toContain("hunter2");
    expect(text).not.toContain("abc");
    expect(text).not.toContain("shh");
    expect(text).not.toContain("abdullah");
    expect(text).toContain("/home/<user>/project");
    expect(text).toContain("Ubuntu");
  });
});

describe("harbor helpers", () => {
  it("formats bytes including signed deltas", () => {
    expect(formatHarborBytes(undefined, "—")).toBe("—");
    expect(formatHarborBytes(0, "—")).toBe("0 B");
    expect(formatHarborBytes(2048, "—")).toBe("2 KB");
    expect(formatHarborBytes(-5 * 1024 * 1024, "—")).toBe("-5.0 MB");
  });

  it("protects essential packages per manager", () => {
    expect(isEssentialPackage("apt", "systemd")).toBe(true);
    expect(isEssentialPackage("apt", "dpkg")).toBe(true);
    expect(isEssentialPackage("pacman", "pacman")).toBe(true);
    expect(isEssentialPackage("apt", "vim")).toBe(false);
  });
});
