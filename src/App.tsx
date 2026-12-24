import { Suspense, lazy, useCallback, useEffect, useMemo, useState } from "react";
import { bootstrap, setupStatus } from "./lib/api";
import type { BootstrapResponse, Session } from "./lib/types";
import { BootScreen } from "./screens/BootScreen";
import { SetupScreen } from "./screens/SetupScreen";
import { UpdatePrompt } from "./components/UpdatePrompt";

// 启动页留在首屏包里（装载阶段必须立刻可渲染）；
// 角色选择与工作台体积大，进入对应阶段时才拉取。
const LoginScreen = lazy(() => import("./screens/LoginScreen").then((m) => ({ default: m.LoginScreen })));
const DashboardScreen = lazy(() =>
  import("./screens/DashboardScreen").then((m) => ({ default: m.DashboardScreen })),
);

type Phase = "boot" | "login" | "app";

/** 版本比较：点分数字，忽略前导 v/V。返回 latest > current。 */
function versionGt(latest: string, current: string): boolean {
  const parse = (text: string) =>
    text.trim().replace(/^[vV]/, "").split(".").map((part) => parseInt(part, 10) || 0);
  const left = parse(latest);
  const right = parse(current);
  const len = Math.max(left.length, right.length);
  for (let i = 0; i < len; i += 1) {
    const l = left[i] ?? 0;
    const r = right[i] ?? 0;
    if (l !== r) return l > r;
  }
  return false;
}

/**
 * 应用外壳：启动装载 -> 角色选择 -> 工作台。
 * 与 PySide6 版一致，注销会回到角色选择并重新拉取角色/部门。
 */
export default function App() {
  const [phase, setPhase] = useState<Phase>("boot");
  const [boot, setBoot] = useState<BootstrapResponse | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [session, setSession] = useState<Session | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  // null = 还没读到；true = 缺关键配置，先进配置页，不去撞一次数据库连接失败。
  const [needsSetup, setNeedsSetup] = useState<boolean | null>(null);

  useEffect(() => {
    let alive = true;
    setupStatus()
      .then((status) => {
        if (alive) setNeedsSetup(status.needs_setup);
      })
      // 读不到配置状态就按「已配置」处理：让启动页照常给出它自己的错误，别把入口堵死。
      .catch(() => {
        if (alive) setNeedsSetup(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const load = useCallback(async () => {
    setPhase("boot");
    setBootError(null);
    try {
      const data = await bootstrap();
      setBoot(data);
      setPhase("login");
    } catch (err) {
      setBootError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    if (needsSetup !== false) return;
    // reloadKey 只作「重新拉取」触发器：注销后要让角色/部门重新读库，
    // 但取值本身不参与请求内容，这里显式读一次以声明依赖。
    void reloadKey;
    void load();
  }, [load, reloadKey, needsSetup]);

  const handleEnter = useCallback((next: Session) => {
    setSession(next);
    setPhase("app");
  }, []);

  const handleLogout = useCallback(() => {
    setSession(null);
    // 重新拉一次角色/部门，管理员可能刚在别处改过
    setReloadKey((k) => k + 1);
  }, []);

  const content = useMemo(() => {
    // 缺关键配置：先填配置（写完会重启），不去撞数据库连接失败。
    if (needsSetup) {
      return <SetupScreen />;
    }
    // 版本闸门：数据库里的最新版本高于本构建时阻断进入（与 Python 版强制退出对齐）。
    if (boot?.latest_version != null && versionGt(boot.latest_version, boot.app_version)) {
      return (
        <div className="flex h-full w-full items-center justify-center">
          <div className="w-[460px] rounded-2xl border border-status-rose-text/40 bg-status-rose-background px-10 py-9 text-center shadow-lg">
            <div className="text-lg font-semibold text-text-error-primary">版本已过期</div>
            <div className="mt-3 text-sm leading-relaxed text-text-secondary">
              当前版本 {boot.app_version}，最新版本 {boot.latest_version}。
              <br />
              请联系管理员升级后再使用。
            </div>
          </div>
        </div>
      );
    }
    if (phase === "boot") {
      return <BootScreen data={boot} error={bootError} onRetry={() => setReloadKey((k) => k + 1)} />;
    }
    if (phase === "login" && boot) {
      return <LoginScreen data={boot} onEnter={handleEnter} />;
    }
    if (phase === "app" && boot && session) {
      return <DashboardScreen boot={boot} session={session} onLogout={handleLogout} />;
    }
    return <BootScreen data={boot} error={bootError} onRetry={() => setReloadKey((k) => k + 1)} />;
  }, [phase, boot, bootError, session, handleEnter, handleLogout, needsSetup]);

  return (
    <div className="h-full w-full overflow-hidden bg-background-full">
      {/* 角色选择 / 工作台 chunk 落地前先顶一帧启动页，避免白屏与布局跳动 */}
      <Suspense
        fallback={<BootScreen data={null} error={null} onRetry={() => setReloadKey((k) => k + 1)} />}
      >
        {content}
      </Suspense>
      {/* 启动时查一次更新：有新版本才弹窗，缺配置时不查（先把配置填了） */}
      {needsSetup === false ? <UpdatePrompt /> : null}
    </div>
  );
}
