import { useCallback, useEffect, useState } from "react";
import { RiErrorWarningLine, RiInformationLine, RiKeyLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import { Radio, RadioGroup } from "@/components/base/radio/radio";
import { appRestart, setupFetch, setupSave, setupStatus } from "../lib/api";
import type { SetupOutcome, SetupStatus } from "../lib/types";

/**
 * 手动配置表单：数据库地址 / 端口 / 选库 / 密码 / 管理员密码 / Token。
 *
 * 这是兜底路径——配置地址拉不到时才用。首选是 {@link SetupFetchForm}：只填一个内网地址，
 * 配置由那边给，不用在这台机器上敲密码。
 *
 * 密码只写不读：后端只回「有没有配置」，留空即保持原样。
 * 写完必须重启才生效：配置加载、连接池、媒体服务器都走同一条启动路径，
 * 不做「半新半旧」的热替换。
 */

/**
 * 首选路径：只填一个内网配置地址，把那边的 `.env` 文本拉回来写进本机。
 *
 * 地址返回什么格式：`.env` 文本（`KEY=VALUE`，可带 `#` 注释），与本机 `.env` 同一格式，
 * 运维把现成的 `.env` 挂到内网 web 上就行。只认 DB_HOST / DB_PORT / DB_SWITCH /
 * DB1_PASSWORD / DB2_PASSWORD / ADMIN_PASSWORD / API_TOKEN，其余键忽略。
 *
 * 密码不回显：后端只回「写进了哪些键」，值不出 Rust 侧。
 */
export function SetupFetchForm() {
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<SetupOutcome | null>(null);

  useEffect(() => {
    let alive = true;
    setupStatus()
      .then((data) => {
        if (alive && data.config_url) setUrl(data.config_url);
      })
      .catch(() => {
        // 读不到状态不影响用：地址手填即可。
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const handleFetch = useCallback(async () => {
    if (!url.trim()) {
      setError("先填配置地址");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await setupFetch(url.trim());
      setOutcome(result);
      // 写成功且连得上：直接重启，省掉一次「点确定」。
      if (result.ok) void appRestart();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }, [url]);

  return (
    <div className="space-y-4">
      <Input
        label="配置地址"
        value={url}
        onChange={setUrl}
        placeholder="http://192.168.0.10/wms.env"
        isDisabled={loading}
      />

      <div className="flex items-start gap-2 text-xs text-text-secondary">
        <RiInformationLine className="mt-px size-3.5 shrink-0" aria-hidden />
        <span>
          地址可以返回明文 <bdi className="font-mono">.env</bdi> 文本（<bdi className="font-mono">KEY=VALUE</bdi>
          ，可带注释），也可以返回用 <bdi className="font-mono">scripts/encrypt-env-shared.mjs</bdi>{" "}
          生成的加密文件（<bdi className="font-mono">WMSENC2:</bdi> 开头）——应用内置密钥，设备拉到就自动解密。
          配置写到本机后用 Windows DPAPI 再加密一层（只有当前用户在这台机器上能解开）；不进安装包、不上传，
          保存后应用会重启。
          <br />
          内网明文 http：同一局域网内被抓包就能看到里面的数据库密码，只在公司内网用。
        </span>
      </div>

      {error ? (
        <div className="flex items-start gap-1.5 rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
          <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
          <span className="min-w-0 break-all">{error}</span>
        </div>
      ) : null}

      {outcome ? (
        <div
          className={
            outcome.ok
              ? "rounded-lg border border-status-lime-text/40 bg-status-lime-background px-3 py-2 text-xs text-status-lime-text"
              : "rounded-lg border border-status-amber-text/40 bg-status-amber-background px-3 py-2 text-xs text-status-amber-text"
          }
        >
          <div>{outcome.message}</div>
          {outcome.received.length ? (
            <div className="mt-1 break-all">写入了：{outcome.received.join("、")}</div>
          ) : null}
          {outcome.connect_error ? <div className="mt-1">原因：{outcome.connect_error}</div> : null}
          {outcome.ok ? null : (
            <div className="mt-2">
              <Button variant="secondary" size="small" onClick={() => void appRestart()}>
                仍然重启
              </Button>
            </div>
          )}
        </div>
      ) : null}

      <div className="flex items-center gap-2">
        <Button variant="primary" size="small" disabled={busy || loading} onClick={() => void handleFetch()}>
          {busy ? "获取中…" : "获取配置并重启"}
        </Button>
      </div>
    </div>
  );
}

export function SetupForm({ compact = false }: { compact?: boolean }) {
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<SetupOutcome | null>(null);

  const [host, setHost] = useState("");
  const [port, setPort] = useState("3306");
  const [dbSwitch, setDbSwitch] = useState("");
  const [db1Password, setDb1Password] = useState("");
  const [db2Password, setDb2Password] = useState("");
  const [adminPassword, setAdminPassword] = useState("");
  const [apiToken, setApiToken] = useState("");

  useEffect(() => {
    let alive = true;
    setupStatus()
      .then((data) => {
        if (!alive) return;
        setStatus(data);
        setHost(data.db_host);
        setPort(String(data.db_port));
        setDbSwitch(data.db_switch);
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

  const handleSave = useCallback(async () => {
    const portNumber = Number.parseInt(port, 10);
    if (!Number.isInteger(portNumber) || portNumber <= 0 || portNumber > 65535) {
      setError("端口必须是 1-65535 之间的整数");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const result = await setupSave({
        db_host: host.trim(),
        db_port: portNumber,
        db_switch: dbSwitch,
        db1_password: db1Password,
        db2_password: db2Password,
        admin_password: adminPassword,
        api_token: apiToken,
      });
      setOutcome(result);
      // 写成功且连得上：直接重启，省掉一次「点确定」。
      if (result.ok) void appRestart();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }, [host, port, dbSwitch, db1Password, db2Password, adminPassword, apiToken]);

  if (loading) {
    return (
      <div className="py-6 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">
        读取当前配置...
      </div>
    );
  }

  const selected = status?.targets.find((t) => t.switch === dbSwitch);
  const passwordHint = (configured: boolean) =>
    configured ? "已配置，留空则保持原样" : "未配置，必填";

  return (
    <div className={compact ? "space-y-4" : "space-y-5"}>
      {status?.missing.length ? (
        <div className="flex items-start gap-2 rounded-lg border border-status-amber-text/40 bg-status-amber-background px-3 py-2.5 text-xs text-status-amber-text">
          <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
          <span>还缺：{status.missing.join("、")}</span>
        </div>
      ) : null}

      <div className="grid grid-cols-[1fr_120px] gap-3">
        <Input
          label="数据库地址"
          value={host}
          onChange={setHost}
          placeholder="例如 192.168.0.54"
          isRequired
        />
        <Input label="端口" value={port} onChange={setPort} placeholder="3306" isRequired />
      </div>

      <div>
        <div className="mb-1.5 text-xs text-text-secondary">当前使用的库</div>
        <RadioGroup
          aria-label="选择当前使用的数据库"
          value={dbSwitch}
          onChange={setDbSwitch}
          className="gap-2"
        >
          {(status?.targets ?? []).map((target) => (
            <Radio
              key={target.switch}
              value={target.switch}
              size="sm"
              className="min-w-0 text-body-2-regular text-text-primary tracking-normal leading-normal"
            >
              <span className="flex flex-col gap-0.5">
                <span>{target.label}</span>
                <span className="font-mono text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                  {target.name} · 账号 {target.user}
                  {target.password_configured ? " · 密码已配置" : " · 密码未配置"}
                </span>
              </span>
            </Radio>
          ))}
        </RadioGroup>
      </div>

      {selected?.prod ? (
        <div className="flex items-start gap-2 rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2.5 text-xs text-text-error-primary">
          <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
          <span>
            选的是生产库 <bdi className="font-mono">{selected.name}</bdi>
            ，里面的数据都是真实的。保存后应用会连到生产库。
          </span>
        </div>
      ) : null}

      <div className="grid grid-cols-2 gap-3">
        <Input
          label="测试库密码（cs1）"
          type="password"
          value={db2Password}
          onChange={setDb2Password}
          placeholder={passwordHint(
            status?.targets.find((t) => t.pw_key === "DB2_PASSWORD")?.password_configured ?? false,
          )}
        />
        <Input
          label="生产库密码（mcs_by_takuya）"
          type="password"
          value={db1Password}
          onChange={setDb1Password}
          placeholder={passwordHint(
            status?.targets.find((t) => t.pw_key === "DB1_PASSWORD")?.password_configured ?? false,
          )}
        />
      </div>

      <div className="grid grid-cols-2 gap-3">
        <Input
          label="管理员登录密码"
          type="password"
          value={adminPassword}
          onChange={setAdminPassword}
          placeholder={passwordHint(status?.admin_password_set ?? false)}
        />
        <Input
          label="外部工单系统 API Token（可留空）"
          type="password"
          value={apiToken}
          onChange={setApiToken}
          placeholder={status?.api_token_set ? "已配置，留空则保持原样" : "未配置，可留空"}
        />
      </div>

      <div className="flex items-start gap-2 text-xs text-text-secondary">
        <RiInformationLine className="mt-px size-3.5 shrink-0" aria-hidden />
        <span>
          配置写到本机 <bdi className="font-mono">{status?.env_path || ".env"}</bdi>
          ，不会进安装包，也不会上传。保存后应用会重启。
        </span>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
          {error}
        </div>
      ) : null}

      {outcome ? (
        <div
          className={
            outcome.ok
              ? "rounded-lg border border-status-lime-text/40 bg-status-lime-background px-3 py-2 text-xs text-status-lime-text"
              : "rounded-lg border border-status-amber-text/40 bg-status-amber-background px-3 py-2 text-xs text-status-amber-text"
          }
        >
          <div>{outcome.message}</div>
          {outcome.connect_error ? <div className="mt-1">原因：{outcome.connect_error}</div> : null}
          {outcome.ok ? null : (
            <div className="mt-2">
              <Button variant="secondary" size="small" onClick={() => void appRestart()}>
                仍然重启
              </Button>
            </div>
          )}
        </div>
      ) : null}

      <div className="flex items-center gap-2">
        <Button variant="primary" size="small" disabled={saving} onClick={() => void handleSave()}>
          {saving ? "保存中…" : "保存并重启"}
        </Button>
      </div>
    </div>
  );
}

/** 启动时的全屏配置页：检测到缺关键配置就顶在最前面，不让用户先撞一次连接失败。 */
export function SetupScreen() {
  return (
    <div className="flex h-full w-full items-center justify-center overflow-auto p-6">
      <div className="w-[640px] rounded-2xl border border-separator-border bg-background-primary-default px-8 py-7 shadow-lg">
        <div className="flex items-center gap-4">
          <div className="flex h-12 w-12 items-center justify-center rounded-xl bg-accent-500/15">
            <RiKeyLine className="size-6 text-accent-400" aria-hidden />
          </div>
          <div>
            <div className="text-lg font-medium tracking-wide text-text-primary">首次配置</div>
            <div className="mt-1 text-xs text-text-secondary">
              填一个内网配置地址，数据库与管理员密码从那里取
            </div>
          </div>
        </div>

        <div className="mt-6">
          <SetupFetchForm />
        </div>

        <details className="mt-6 border-t border-separator-border pt-4">
          <summary className="cursor-pointer text-xs text-text-secondary">
            配置地址拉不到？手动填写
          </summary>
          <div className="mt-4">
            <SetupForm compact />
          </div>
        </details>
      </div>
    </div>
  );
}
