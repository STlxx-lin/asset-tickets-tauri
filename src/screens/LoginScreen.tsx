import { useCallback, useEffect, useMemo, useState } from "react";
import { RiErrorWarningLine, RiFlashlightLine, RiInformationLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Checkbox } from "@/components/base/checkbox/checkbox";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Input } from "@/components/base/input/input";
import { Radio, RadioGroup } from "@/components/base/radio/radio";
import { adminLogin, dbSwitch, dbTargets } from "../lib/api";
import { cx } from "@/utils/cx";
import {
  ADMIN_ROLE,
  MERGED_ROLE,
  expandRole,
  displayRoles,
  type BootstrapResponse,
  type DbTargetView,
  type Session,
} from "../lib/types";

/**
 * 切换数据库弹窗：列出可选的库，选中后调用 `db_switch`。
 *
 * 切换只在运行期生效（不写 `.env`），重启回到配置指定的库 —— 这样「切错了重启就恢复」
 * 是可靠兜底。探测失败时后端不会真切，这里把原因原样展示。
 */
function DbSwitchDialog({
  onClose,
  onSwitched,
}: {
  onClose: () => void;
  onSwitched: (message: string) => void;
}) {
  const [targets, setTargets] = useState<DbTargetView[]>([]);
  const [selected, setSelected] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** 切到生产库前的显式确认；换选其它库时复位。 */
  const [prodConfirmed, setProdConfirmed] = useState(false);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    dbTargets()
      .then((list) => {
        if (!alive) return;
        setTargets(list);
        setSelected(list.find((t) => t.active)?.switch ?? list[0]?.switch ?? "");
      })
      .catch((err: unknown) => {
        if (alive) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const handleSwitch = useCallback(async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      const outcome = await dbSwitch(selected);
      if (outcome.ok) {
        onSwitched(outcome.message);
        onClose();
      } else {
        setError(outcome.message);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }, [selected, onClose, onSwitched]);

  const selectedTarget = targets.find((t) => t.switch === selected);
  const isSame = selectedTarget?.active ?? false;
  // 选中的是生产库且还没确认 → 切换按钮禁用，必须先勾一下。
  // 两个库结构相同、只差数据，靠标签提醒不够，加一道显式确认。
  const needsProdConfirm = Boolean(selectedTarget?.prod) && !isSame && !prodConfirmed;

  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="sm">
      {({ close }) => (
        <>
          <ModalHeader
            title="切换数据库"
            description="切换只在本次运行生效，重启后回到 .env 指定的库"
            closeLabel="关闭"
          />
          <ModalBody>
            {loading ? (
              <div className="py-6 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                读取可用库...
              </div>
            ) : targets.length === 0 ? (
              <div className="py-6 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                没有可切换的库
              </div>
            ) : (
              <RadioGroup
                aria-label="选择目标数据库"
                value={selected}
                onChange={(next) => {
                  setSelected(next);
                  setProdConfirmed(false);
                  setError(null);
                }}
                className="gap-2"
              >
                {targets.map((target) => (
                  <Radio
                    key={target.switch}
                    value={target.switch}
                    size="sm"
                    className="min-w-0 text-body-2-regular text-text-primary tracking-normal leading-normal"
                  >
                    <span className="flex flex-col gap-0.5">
                      <span>{target.label}</span>
                      <span className="font-mono text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                        {target.name}
                        {" · 账号 "}
                        {target.user}
                        {target.active ? " · 当前生效" : ""}
                      </span>
                    </span>
                  </Radio>
                ))}
              </RadioGroup>
            )}

            {selectedTarget && !selectedTarget.password_configured ? (
              <div className="mt-3 flex items-start gap-1.5 rounded-lg border border-status-amber-text/40 bg-status-amber-background px-3 py-2 text-xs text-status-amber-text">
                <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
                <span>
                  目标库没有配置密码（检查 .env 中的 DB1_PASSWORD / DB2_PASSWORD），切换会失败。
                </span>
              </div>
            ) : null}

            {selectedTarget?.prod && !isSame ? (
              <div className="mt-3 flex flex-col gap-2 rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2.5 text-xs text-text-error-primary">
                <span className="flex items-start gap-1.5">
                  <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
                  <span>
                    正在切到生产库 <bdi className="font-mono">{selectedTarget.name}</bdi>
                    ，里面的数据都是真实的。切过去后的增删改会直接落在生产上。
                  </span>
                </span>
                <Checkbox size="sm" isSelected={prodConfirmed} onChange={setProdConfirmed}>
                  我确认要操作生产库数据
                </Checkbox>
              </div>
            ) : null}

            {error ? (
              <div className="mt-3 flex items-start gap-1.5 text-xs text-text-error-primary">
                <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
                <span>{error}</span>
              </div>
            ) : null}
          </ModalBody>
          <ModalFooter>
            <Button
              variant="secondary"
              size="small"
              type="button"
              onClick={() => {
                close();
                onClose();
              }}
            >
              取消
            </Button>
            <Button
              variant="primary"
              size="small"
              type="button"
              disabled={busy || loading || !selected || isSame || needsProdConfirm}
              onClick={handleSwitch}
            >
              {busy
                ? "切换中..."
                : isSame
                  ? "当前已是该库"
                  : needsProdConfirm
                    ? "请先勾选确认"
                    : "切换"}
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}

/**
 * 角色选择页：对应 PySide6 的 CharacterSelection（character_selection.py）。
 * 身份 = 本机内网 IP 命中 mcs_by_takuya_users.ip；未命中只能管理员登录。
 */
export function LoginScreen({
  data,
  onEnter,
}: {
  data: BootstrapResponse;
  onEnter: (session: Session) => void;
}) {
  const user = useMemo(
    () => data.users.find((u) => u.ip.trim() === data.local_ip.trim()) ?? null,
    [data.users, data.local_ip],
  );

  const rawRoles = useMemo(
    () => (user?.role ?? "").split(",").map((r) => r.trim()).filter(Boolean),
    [user],
  );
  const depts = useMemo(
    () => (user?.department ?? "").split(",").map((d) => d.trim()).filter(Boolean),
    [user],
  );
  const roles = useMemo(() => displayRoles(rawRoles), [rawRoles]);
  const [selectedRole, setSelectedRole] = useState(roles[0] ?? "");

  const [adminOpen, setAdminOpen] = useState(false);
  const [adminPw, setAdminPw] = useState("");
  const [adminError, setAdminError] = useState<string | null>(null);
  const [dbOpen, setDbOpen] = useState(false);
  const [dbNotice, setDbNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const enterUser = () => {
    if (!user) return;
    onEnter({
      userName: user.name,
      roles: expandRole(selectedRole, rawRoles),
      // 全部角色：办理弹窗里允许临时切换身份，不受登录时这次选择限制
      allRoles: rawRoles,
      displayRole: selectedRole,
      departments: depts,
      isAdmin: false,
    });
  };

  const submitAdmin = async () => {
    if (!adminPw.trim()) {
      setAdminError("请输入管理员密码");
      return;
    }
    setBusy(true);
    setAdminError(null);
    let sessionToken: number | undefined;
    try {
      const result = await adminLogin(adminPw);
      if (!result.ok) {
        setAdminError(result.error ?? "登录失败");
        return;
      }
      sessionToken = result.token ?? undefined;
      setAdminOpen(false);
      setAdminPw("");
      onEnter({
        userName: ADMIN_ROLE,
        roles: [ADMIN_ROLE],
        allRoles: [ADMIN_ROLE],
        displayRole: ADMIN_ROLE,
        // 管理员可查看全部产线（与 Python 版一致）
        departments: data.departments,
        isAdmin: true,
        adminToken: sessionToken,
      });
    } catch (err) {
      // 命令错误也要显示在弹窗里，避免“点了没反应”
      setAdminError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative flex h-full w-full items-center justify-center overflow-hidden px-8">
      {/* 背景氛围：光晕 + 网格，避免大面积纯黑显得空 */}
      <div className="pointer-events-none absolute inset-0" aria-hidden>
        <div className="absolute left-[30%] top-1/2 size-[760px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-accent-500 opacity-[0.09] blur-[130px]" />
        <div className="absolute right-[10%] top-[8%] size-[340px] rounded-full bg-accent-400 opacity-[0.06] blur-[110px]" />
        <div className="absolute bottom-[6%] right-[26%] size-[300px] rounded-full bg-status-purple-text opacity-[0.06] blur-[110px]" />
        <div
          className="absolute inset-0 opacity-[0.3]"
          style={{
            backgroundImage:
              "linear-gradient(to right, var(--color-separator-border) 1px, transparent 1px), linear-gradient(to bottom, var(--color-separator-border) 1px, transparent 1px)",
            backgroundSize: "48px 48px",
            maskImage: "radial-gradient(ellipse 80% 70% at 50% 50%, #000 25%, transparent 78%)",
            WebkitMaskImage: "radial-gradient(ellipse 80% 70% at 50% 50%, #000 25%, transparent 78%)",
          }}
        />
      </div>

      <div className="relative flex w-full max-w-[1040px] overflow-hidden rounded-xl border border-border-button-default bg-background-primary-default/95 shadow-[0_30px_90px_-24px_rgba(0,0,0,0.9)] backdrop-blur-sm">
        {/* 左栏：品牌与说明，纯展示 */}
        <aside className="wms-login-brand relative flex w-[44%] flex-col justify-between overflow-hidden border-r border-separator-border bg-background-secondary-default p-9">
          <div className="pointer-events-none absolute -left-16 -top-16 size-[280px] rounded-full bg-accent-500 opacity-[0.16] blur-[80px]" />
          <div className="relative">
            <div className="flex items-center gap-2.5">
              <div className="grid size-10 place-items-center rounded-xl bg-accent-500">
                <RiFlashlightLine className="size-5 text-text-primary" aria-hidden />
              </div>
              <div>
                <div className="text-body-medium tracking-wide text-text-primary leading-normal">工单管理系统</div>
                <div className="mt-0.5 text-caption-2-regular tracking-[0.2em] text-text-tertiary leading-normal">MATERIAL WORK ORDER</div>
              </div>
            </div>

            <div className="mt-10 text-title-1-medium leading-[1.3] text-text-primary tracking-normal">
              标签与物料
              <br />
              全流程协同
            </div>
            <p className="mt-3 max-w-[280px] text-body-2-regular leading-relaxed text-text-secondary tracking-normal">
              从采购立项到美工、剪辑交付，一张工单串起产线、素材与审核。
            </p>
          </div>

          <div className="relative mt-auto space-y-3.5 pt-10">
            {[
              ["01", "采购 / 运营 / 销售", "创建工单并跟进"],
              ["02", "摄影 / 美工 / 剪辑", "领取素材并提交"],
              ["03", "审核 / 审批", "把关交付质量"],
            ].map(([step, title, desc]) => (
              <div key={step} className="flex items-start gap-3">
                <span className="mt-0.5 rounded bg-accent-500/12 px-1.5 py-0.5 font-mono text-caption-2-medium text-accent-300 tracking-normal leading-normal">
                  {step}
                </span>
                <div>
                  <div className="text-body-2-semibold text-text-primary tracking-normal leading-normal">{title}</div>
                  <div className="mt-0.5 text-caption-1-regular text-text-tertiary tracking-normal leading-normal">{desc}</div>
                </div>
              </div>
            ))}
          </div>
        </aside>

        {/* 右栏：身份确认 */}
        <section className="flex min-w-0 flex-1 flex-col px-10 py-8">
          <div className="text-caption-2-semibold tracking-[0.16em] text-text-tertiary leading-normal">身份确认</div>

          {user ? (
            <>
              <div className="mt-3 flex items-center gap-3.5">
                <div className="grid size-12 shrink-0 place-items-center rounded-full bg-accent-500/15 text-lg font-medium text-accent-300">
                  {user.name.slice(0, 1).toUpperCase()}
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-title-2-medium leading-tight text-text-primary tracking-normal">
                    {user.name}
                  </div>
                  <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                    <span className="shrink-0 rounded-md bg-accent-500/12 px-2 py-0.5 font-mono text-caption-2-semibold text-accent-300 tracking-normal leading-normal">
                      {user.ip}
                    </span>
                    {/* 部门可能多达十几个：只展示前两个 + 计数，完整列表走 title，
                        避免把标签撑成两行、把卡片顶宽。 */}
                    {depts.length ? (
                      <>
                        {depts.slice(0, 2).map((d) => (
                          <span
                            key={d}
                            className="max-w-[132px] truncate rounded-md bg-background-tertiary-default px-2 py-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal"
                          >
                            {d}
                          </span>
                        ))}
                        {depts.length > 2 ? (
                          <span
                            className="shrink-0 cursor-default rounded-md bg-background-tertiary-default px-2 py-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal"
                            title={depts.join("\n")}
                          >
                            +{depts.length - 2}
                          </span>
                        ) : null}
                      </>
                    ) : (
                      <span className="rounded-md bg-background-tertiary-default px-2 py-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                        未分配部门
                      </span>
                    )}
                  </div>
                </div>
              </div>

              {roles.length > 1 && (
                <div className="mt-6 rounded-xl border border-separator-border bg-background-secondary-default p-4">
                  <div className="mb-3 text-caption-2-semibold tracking-wide text-text-secondary leading-normal">
                    请选择当前登录角色（共 {roles.length} 个）
                  </div>
                  <RadioGroup
                    aria-label="登录角色"
                    value={selectedRole}
                    onChange={setSelectedRole}
                    className="grid grid-cols-2 gap-x-4 gap-y-2.5"
                  >
                    {roles.map((role) => (
                      <Radio
                        key={role}
                        value={role}
                        size="sm"
                        className="min-w-0 text-body-2-regular text-text-primary tracking-normal leading-normal"
                      >
                        {role === MERGED_ROLE ? "后期审批（视频 + 美工）" : role}
                      </Radio>
                    ))}
                  </RadioGroup>
                </div>
              )}

              <div className="mt-5 flex items-start gap-2 rounded-lg bg-status-yellow-text/10 px-3 py-2.5 text-caption-1-regular leading-relaxed text-status-yellow-text tracking-normal">
                <RiInformationLine className="mt-px size-3.5 shrink-0" aria-hidden />
                <span>请确认以上身份信息。如有误，请核查内网 IP 或联系管理员。</span>
              </div>

              <div className="mt-6 flex items-center gap-3">
                <Button variant="primary" className="flex-1" onClick={enterUser}>
                  确认进入
                </Button>
                <Button variant="secondary" onClick={() => setAdminOpen(true)}>
                  管理员登录
                </Button>
              </div>
            </>
          ) : (
            <>
              <div className="mt-4 flex items-start gap-3 rounded-xl border border-status-rose-text/40 bg-status-rose-background px-4 py-3.5">
                <span className="mt-0.5 grid size-7 shrink-0 place-items-center rounded-full bg-text-error-primary/15 text-body-2-regular text-text-error-primary tracking-normal leading-normal">
                  !
                </span>
                <div>
                  <div className="text-body-2-semibold text-text-error-primary tracking-normal leading-normal">未识别到本机用户</div>
                  <div className="mt-1 font-mono text-caption-2-regular text-text-secondary tracking-normal leading-normal">IP：{data.local_ip}</div>
                  <div className="mt-1 text-caption-2-regular leading-relaxed text-text-secondary tracking-normal">
                    请确认设备已连接内网，或联系管理员将此 IP 加入用户表。
                  </div>
                </div>
              </div>
              <div className="mt-6">
                <Button variant="secondary" className="w-full" onClick={() => setAdminOpen(true)}>
                  管理员登录
                </Button>
              </div>
            </>
          )}

          <div className="mt-auto flex items-center justify-between border-t border-separator-border pt-4 text-caption-2-regular tracking-normal leading-normal">
            <span className="flex items-center gap-1.5 font-mono text-text-secondary">
              <span
                className={cx("size-1.5 rounded-full ", data.db_connected ? "bg-status-lime-text" : "bg-text-error-primary")}
              />
              <bdi>{data.db_name || "未知库"}@{data.db_host || "未知主机"}</bdi>
              {typeof data.db_prod === "boolean" ? (
                <span
                  className={cx(
                    "rounded px-1.5 py-0.5 text-caption-2-medium tracking-normal",
                    data.db_prod
                      ? "bg-status-rose-background text-text-error-primary"
                      : "bg-background-tertiary-default text-text-secondary",
                  )}
                  title={data.db_prod ? "当前连的是生产库，改动会落到真实数据" : "当前连的是测试库"}
                >
                  {data.db_prod ? "生产库" : "测试库"}
                </span>
              ) : null}
            </span>
            <span className="flex items-center gap-3">
              <button
                type="button"
                className="cursor-pointer text-text-secondary underline-offset-2 transition hover:text-text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                onClick={() => setDbOpen(true)}
              >
                切换数据库
              </button>
              <span className="text-text-tertiary">{data.app_version}</span>
            </span>
          </div>
        </section>
      </div>

      {adminOpen && (
        <Modal
          isOpen
          onOpenChange={(open) => {
            if (!open) {
              setAdminOpen(false);
              setAdminPw("");
              setAdminError(null);
            }
          }}
          size="sm"
        >
          {({ close }) => (
            <form
              onSubmit={(event) => {
                event.preventDefault();
                if (!busy) submitAdmin();
              }}
            >
              <ModalHeader title="管理员登录" description="请输入 .env 中配置的管理员密码" closeLabel="关闭" />
              <ModalBody>
                <Input
                  type="password"
                  value={adminPw}
                  onChange={(value) => setAdminPw(value)}
                  placeholder="请输入管理员密码"
                  aria-label="管理员密码"
                  autoFocus
                />
                {adminError ? (
                  <div className="mt-2 flex items-start gap-1.5 text-xs text-text-error-primary">
                    <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
                    <span>{adminError}</span>
                  </div>
                ) : null}
              </ModalBody>
              <ModalFooter>
                <Button
                  variant="secondary"
                  size="small"
                  type="button"
                  onClick={() => {
                    close();
                    setAdminOpen(false);
                    setAdminPw("");
                    setAdminError(null);
                  }}
                >
                  取消
                </Button>
                <Button variant="primary" size="small" type="submit" disabled={busy}>
                  {busy ? "验证中..." : "确定"}
                </Button>
              </ModalFooter>
            </form>
          )}
        </Modal>
      )}

      {dbNotice ? (
        <div className="mt-3 flex items-start gap-1.5 text-center text-caption-2-regular text-status-lime-text tracking-normal leading-normal">
          <span className="w-full">{dbNotice}，正在重新加载…</span>
        </div>
      ) : null}

      {dbOpen && (
        <DbSwitchDialog
          onClose={() => setDbOpen(false)}
          onSwitched={(message) => {
            setDbNotice(message);
            // 换库后本机 IP 在目标库里可能是另一个人，甚至没登记：
            // 重载窗口让 bootstrap 用新库重新解析身份，比在前端猜更可靠。
            window.setTimeout(() => window.location.reload(), 600);
          }}
        />
      )}
    </div>
  );
}
