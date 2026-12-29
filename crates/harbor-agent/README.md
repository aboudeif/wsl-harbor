# harbor-agent

In-distro agent for WSL Harbor. Speaks JSON-lines over stdin/stdout; opens
**no network ports**. The Windows host deploys it into a distro (with user
consent) at `~/.local/share/wsl-harbor/harbor-agent` and runs it per request
through `wsl.exe`.

## Protocol

One request per line, one response per line:

```json
{"id":1,"method":"packages.list","params":{"manager":"apt"},"confirm":false,"confirmRoot":false}
{"id":1,"ok":true,"agentVersion":"1.0.3","protocol":1,"result":{...}}
{"id":1,"ok":false,"agentVersion":"1.0.3","protocol":1,"error":{"code":"refused","message":"..."}}
```

The agent speaks the frontend contract directly (`src/types/harbor.ts`):
`system.info`, `packages.list/search/preview/apply/refresh/sources/sourceSetEnabled`,
`files.list/folderSizes/search/copy/move/rename/mkdir/compress/trash/trashList/trashRestore/trashEmpty/undo/duplicates/preview/write`,
`cleanup.scan/preview/apply`,
`users.list/create/delete/setGroups/setSudo/setShell`, `groups.create/delete`,
`monitor.snapshot/processKill/serviceAction`, `diagnostics.export`.
`files.importWindows/exportWindows/openExternal` are host-only (the Windows
host translates paths and launches Explorer/VS Code/terminal, then calls
`files.copy`); the agent answers `host_only` for them.
Legacy aliases (`apps.*`, `users.groups/sudoCheck`, `monitor.processes/...`,
`diagnostics`) map to the same implementations.

Safety rules enforced by the agent itself:

- Mutating methods (`packages.apply/refresh/sourceSetEnabled`,
  `cleanup.apply`, user/group changes, `monitor.processKill/serviceAction`,
  `files.trashEmpty/write`) require `confirm:true`.
- Root is used only with `confirmRoot:true` per request, and only for
  root-capable methods. As a normal user the agent re-executes via
  `sudo -n`; if sudo needs a password it returns `root_unavailable` and the
  host may relaunch it as root (`wsl -u root`) after explicit consent.
  Running as root without the flag still refuses.
- All child processes are argv arrays, never shell strings; package and
  account names are validated (no leading `-`, conservative charset).
- Essential packages (systemd, apt, libc6, kernel*, …) cannot be removed.
  Root/system accounts and protected groups cannot be deleted or modified.
- Protected system paths cannot be trashed/moved/renamed/edited; cleanup
  only touches cache/logs/temp/trash allowlisted locations, after a scan
  and preview. Package sources can only be toggled in the manager's own
  source files under `/etc`.
- File operations return an `undoToken` (trash restore, move-back,
  remove-created, previous-content restore).
- Env values and command lines matching key/token/password/secret/etc. are
  redacted; diagnostics contain no hostname, username, IPs, or environment.

## Build (static musl)

From the repository root:

```sh
bash scripts/build-harbor-agent.sh
```

That builds both targets and copies the binaries to
`src-tauri/resources/harbor-agent-x86_64-musl` and
`src-tauri/resources/harbor-agent-aarch64-musl` (gitignored build
artifacts; CI and the release workflow build them fresh before bundling).
A static musl binary runs on glibc and musl distros alike, WSL1 and WSL2
(WSL1 has no systemd, so `monitor.snapshot` reports `init:"none"` there).

Tests: `cargo test` in this directory.
