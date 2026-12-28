import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Input, Select } from "../ui/Input";
import { HARBOR_CONFIG, USER_COMMAND_TEMPLATES, fillTemplate } from "../../constants/harbor";
import { harborService } from "../../services/harborService";
import type { HarborAck, HarborGroup, HarborUser } from "../../types/harbor";
import {
  CommandBlock,
  ConfirmModal,
  EmptyRow,
  ErrorLine,
  Ltr,
  MessageLine,
  Section,
  tableClass,
  tdClass,
  thClass,
  useHarborAction,
  type ConfirmRequest,
  type HarborPanelProps,
} from "./shared";

export function UsersPanel({ distro, unavailable, onUnavailable }: HarborPanelProps) {
  const { t } = useTranslation("harbor");
  const { busy, error, message, setMessage, run } = useHarborAction(onUnavailable);
  const [users, setUsers] = useState<HarborUser[]>([]);
  const [groups, setGroups] = useState<HarborGroup[]>([]);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [newUser, setNewUser] = useState("");
  const [newShell, setNewShell] = useState<string>(HARBOR_CONFIG.shells[0]);
  const [newGroups, setNewGroups] = useState("");
  const [newSudo, setNewSudo] = useState(false);
  const [newGroup, setNewGroup] = useState("");
  const [groupEdits, setGroupEdits] = useState<Record<string, string>>({});
  const [removeHome, setRemoveHome] = useState<Record<string, boolean>>({});
  const disabled = unavailable || busy;

  const load = useCallback(async () => {
    if (unavailable) return;
    const result = await run(() => harborService.listUsers(distro));
    if (result) {
      setUsers(result.users ?? []);
      setGroups(result.groups ?? []);
    }
  }, [distro, run, unavailable]);

  useEffect(() => {
    void load();
  }, [load]);

  /**
   * Every mutating action first shows the equivalent shell command (and the
   * sudo warning when relevant); nothing runs until the user confirms.
   */
  const confirmAction = (
    title: string,
    command: string,
    action: () => Promise<HarborAck>,
    opts: { danger?: boolean; sudoWarning?: boolean } = {},
  ) => {
    setConfirm({
      title,
      confirmLabel: t("confirm"),
      danger: opts.danger,
      body: (
        <>
          <p>{t("users.confirmBody")}</p>
          <CommandBlock command={command} />
          {opts.sudoWarning && (
            <p className="rounded-lg border border-[rgba(var(--status-warning-rgb),0.4)] bg-[rgba(var(--status-warning-rgb),0.12)] px-3 py-2 text-theme-status-warning">
              {t("users.sudoWarning")}
            </p>
          )}
        </>
      ),
      onConfirm: async () => {
        const ack = await run(action);
        if (ack) {
          setMessage(ack.message ?? t("done"));
          await load();
        }
      },
    });
  };

  const parseGroups = (value: string) =>
    value.split(",").map((g) => g.trim()).filter(Boolean);

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />
      <p className="rounded-lg border border-[rgba(var(--status-warning-rgb),0.4)] bg-[rgba(var(--status-warning-rgb),0.1)] px-3 py-2 text-sm text-theme-status-warning">
        {t("users.sudoWarning")}
      </p>

      <Section
        title={t("users.usersTitle")}
        actions={
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => void load()}>
            {t("refresh")}
          </Button>
        }
      >
        <div className="max-h-[50vh] overflow-auto">
          <table className={tableClass}>
            <thead>
              <tr>
                <th className={thClass}>{t("users.colName")}</th>
                <th className={thClass}>{t("users.colUid")}</th>
                <th className={thClass}>{t("users.colShell")}</th>
                <th className={thClass}>{t("users.colGroups")}</th>
                <th className={thClass}>{t("users.colSudo")}</th>
                <th className={thClass} />
              </tr>
            </thead>
            <tbody>
              {users.length === 0 && <EmptyRow colSpan={6} />}
              {users.map((user) => (
                <tr key={user.name}>
                  <td className={tdClass}>
                    <Ltr className="text-theme-text-primary">{user.name}</Ltr>
                    {user.system && (
                      <div className="text-xs text-theme-text-muted">{t("users.systemUser")}</div>
                    )}
                    {user.home && <div><Ltr className="text-theme-text-muted">{user.home}</Ltr></div>}
                  </td>
                  <td className={tdClass}>{user.uid ?? ""}</td>
                  <td className={tdClass}>
                    <div className="flex items-center gap-1">
                      <Select
                        aria-label={`${t("users.setShell")}: ${user.name}`}
                        value={user.shell ?? HARBOR_CONFIG.shells[0]}
                        disabled={disabled || user.system}
                        onChange={(e) => {
                          const shell = e.target.value;
                          confirmAction(
                            t("users.setShell"),
                            fillTemplate(USER_COMMAND_TEMPLATES.setShell, { name: user.name, shell }),
                            () => harborService.setUserShell(distro, user.name, shell),
                          );
                        }}
                        options={HARBOR_CONFIG.shells.map((shell) => ({ value: shell, label: shell }))}
                      />
                    </div>
                  </td>
                  <td className={tdClass}>
                    <div className="flex min-w-56 items-center gap-1">
                      <Input
                        aria-label={`${t("users.setGroups")}: ${user.name}`}
                        value={groupEdits[user.name] ?? user.groups.join(", ")}
                        disabled={disabled || user.system}
                        dir="ltr"
                        onChange={(e) =>
                          setGroupEdits((prev) => ({ ...prev, [user.name]: e.target.value }))
                        }
                      />
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={disabled || user.system || groupEdits[user.name] === undefined}
                        onClick={() => {
                          const nextGroups = parseGroups(groupEdits[user.name] ?? "");
                          confirmAction(
                            t("users.setGroups"),
                            fillTemplate(USER_COMMAND_TEMPLATES.setGroups, {
                              name: user.name,
                              groups: nextGroups.join(",") || "''",
                            }),
                            () => harborService.setUserGroups(distro, user.name, nextGroups),
                            { sudoWarning: nextGroups.includes("sudo") && !user.isSudo },
                          );
                        }}
                      >
                        {t("apply")}
                      </Button>
                    </div>
                  </td>
                  <td className={tdClass}>
                    <div className="space-y-1">
                      <div>{user.isSudo ? t("users.sudoYes") : t("users.sudoNo")}</div>
                      <Button
                        variant={user.isSudo ? "danger" : "secondary"}
                        size="sm"
                        disabled={disabled || user.system}
                        onClick={() =>
                          confirmAction(
                            user.isSudo ? t("users.revokeSudo") : t("users.grantSudo"),
                            fillTemplate(
                              user.isSudo
                                ? USER_COMMAND_TEMPLATES.revokeSudo
                                : USER_COMMAND_TEMPLATES.grantSudo,
                              { name: user.name },
                            ),
                            () => harborService.setUserSudo(distro, user.name, !user.isSudo),
                            { sudoWarning: !user.isSudo },
                          )
                        }
                      >
                        {user.isSudo ? t("users.revokeSudo") : t("users.grantSudo")}
                      </Button>
                    </div>
                  </td>
                  <td className={tdClass}>
                    <div className="space-y-1">
                      <label className="flex items-center gap-1 text-xs text-theme-text-muted">
                        <input
                          type="checkbox"
                          checked={removeHome[user.name] ?? false}
                          disabled={disabled || user.system}
                          onChange={(e) =>
                            setRemoveHome((prev) => ({ ...prev, [user.name]: e.target.checked }))
                          }
                        />
                        {t("users.removeHome")}
                      </label>
                      <Button
                        variant="danger"
                        size="sm"
                        disabled={disabled || user.system}
                        onClick={() =>
                          confirmAction(
                            t("users.deleteUser"),
                            fillTemplate(
                              removeHome[user.name]
                                ? USER_COMMAND_TEMPLATES.deleteWithHome
                                : USER_COMMAND_TEMPLATES.delete,
                              { name: user.name },
                            ),
                            () => harborService.deleteUser(distro, user.name, removeHome[user.name] ?? false),
                            { danger: true },
                          )
                        }
                      >
                        {t("users.deleteUser")}
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="mt-4 grid gap-3 border-t border-theme-border-secondary pt-4 sm:grid-cols-2 lg:grid-cols-5">
          <Input label={t("users.userName")} value={newUser} disabled={disabled} dir="ltr"
            onChange={(e) => setNewUser(e.target.value)} />
          <Select label={t("users.shell")} value={newShell} disabled={disabled}
            onChange={(e) => setNewShell(e.target.value)}
            options={HARBOR_CONFIG.shells.map((shell) => ({ value: shell, label: shell }))} />
          <Input label={t("users.groups")} value={newGroups} disabled={disabled} dir="ltr"
            onChange={(e) => setNewGroups(e.target.value)} />
          <label className="flex items-center gap-2 pt-6 text-sm text-theme-text-secondary">
            <input type="checkbox" checked={newSudo} disabled={disabled}
              onChange={(e) => setNewSudo(e.target.checked)} />
            {t("users.withSudo")}
          </label>
          <div className="pt-6">
            <Button
              variant="accent"
              size="sm"
              disabled={disabled || !newUser.trim()}
              onClick={() => {
                const name = newUser.trim();
                const userGroups = parseGroups(newGroups);
                const command = userGroups.length
                  ? fillTemplate(USER_COMMAND_TEMPLATES.createWithGroups, {
                      name, shell: newShell, groups: userGroups.join(","),
                    })
                  : fillTemplate(USER_COMMAND_TEMPLATES.create, { name, shell: newShell });
                confirmAction(
                  t("users.createUser"),
                  newSudo ? `${command}\n${fillTemplate(USER_COMMAND_TEMPLATES.grantSudo, { name })}` : command,
                  () => harborService.createUser(distro, { name, shell: newShell, groups: userGroups, sudo: newSudo }),
                  { sudoWarning: newSudo },
                );
              }}
            >
              {t("users.createUser")}
            </Button>
          </div>
        </div>
      </Section>

      <Section title={t("users.groupsTitle")}>
        <div className="max-h-[40vh] overflow-auto">
          <table className={tableClass}>
            <thead>
              <tr>
                <th className={thClass}>{t("users.colName")}</th>
                <th className={thClass}>GID</th>
                <th className={thClass}>{t("users.members")}</th>
                <th className={thClass} />
              </tr>
            </thead>
            <tbody>
              {groups.length === 0 && <EmptyRow colSpan={4} />}
              {groups.map((group) => (
                <tr key={group.name}>
                  <td className={tdClass}><Ltr className="text-theme-text-primary">{group.name}</Ltr></td>
                  <td className={tdClass}>{group.gid ?? ""}</td>
                  <td className={tdClass}><Ltr>{group.members.join(", ")}</Ltr></td>
                  <td className={tdClass}>
                    <Button
                      variant="danger"
                      size="sm"
                      disabled={disabled}
                      onClick={() =>
                        confirmAction(
                          t("users.deleteGroup"),
                          fillTemplate(USER_COMMAND_TEMPLATES.groupDelete, { name: group.name }),
                          () => harborService.deleteGroup(distro, group.name),
                          { danger: true },
                        )
                      }
                    >
                      {t("users.deleteGroup")}
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="mt-4 flex flex-wrap items-end gap-2 border-t border-theme-border-secondary pt-4">
          <div className="min-w-56">
            <Input label={t("users.groupName")} value={newGroup} disabled={disabled} dir="ltr"
              onChange={(e) => setNewGroup(e.target.value)} />
          </div>
          <Button
            variant="accent"
            size="sm"
            disabled={disabled || !newGroup.trim()}
            onClick={() => {
              const name = newGroup.trim();
              confirmAction(
                t("users.createGroup"),
                fillTemplate(USER_COMMAND_TEMPLATES.groupCreate, { name }),
                () => harborService.createGroup(distro, name),
              );
            }}
          >
            {t("users.createGroup")}
          </Button>
        </div>
      </Section>

      <ConfirmModal request={confirm} busy={busy} onClose={() => setConfirm(null)} />
    </div>
  );
}
