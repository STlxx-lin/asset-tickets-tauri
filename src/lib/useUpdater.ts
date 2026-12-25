import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri, updateCheck, updateInstall } from "./api";
import type { UpdateCheck, UpdateProgress } from "./types";

export interface UpdaterState {
  checking: boolean;
  installing: boolean;
  result: UpdateCheck | null;
  error: string | null;
  progress: UpdateProgress | null;
  /** 实时下载速度（字节/秒），由后端滑动窗口算出来；拿不到时为 null。 */
  speed: number | null;
}

export interface UpdaterApi extends UpdaterState {
  check: () => Promise<void>;
  install: () => Promise<void>;
}

/**
 * 更新检查 / 安装的状态机。下载进度由 Rust 侧 `update://progress` 事件推送。
 *
 * `autoCheck`：
 * - `false`：不自动查（设置页手动点）
 * - `true`：只在挂载时查一次
 * - 数字：挂载时查一次，之后**应用开着也每 N 分钟复查一次**
 *
 * 定时复查只在窗口可见时进行（最小化/后台不浪费流量）；从后台切回前台时，
 * 若距上次检查已超过间隔会立刻补查一次——「一直开着」和「切回来」两种情况都能及时发现新版本。
 *
 * 检查失败（离线、镜像全挂）不弹窗，用户在设置页手动点「检查更新」才看到具体原因。
 */
export function useUpdater(autoCheck: boolean | number = false): UpdaterApi {
  const [state, setState] = useState<UpdaterState>({
    checking: false,
    installing: false,
    result: null,
    error: null,
    progress: null,
    speed: null,
  });
  /** 安装中不要再查：会把「正在下载」的状态冲掉。 */
  const installingRef = useRef(false);
  const checkingRef = useRef(false);

  const check = useCallback(async () => {
    if (installingRef.current || checkingRef.current) return;
    checkingRef.current = true;
    setState((prev) => ({ ...prev, checking: true, error: null }));
    try {
      const result = await updateCheck();
      setState((prev) => ({ ...prev, checking: false, result }));
    } catch (err) {
      setState((prev) => ({
        ...prev,
        checking: false,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      checkingRef.current = false;
    }
  }, []);

  const install = useCallback(async () => {
    installingRef.current = true;
    setState((prev) => ({ ...prev, installing: true, error: null, progress: null, speed: null }));
    try {
      await updateInstall();
      // 装完 Rust 侧会直接重启，正常走不到这里；走到了说明没重启成功。
      setState((prev) => ({ ...prev, installing: false }));
    } catch (err) {
      setState((prev) => ({
        ...prev,
        installing: false,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      installingRef.current = false;
    }
  }, []);

  useEffect(() => {
    if (!isTauri) return;
    const pending = listen<UpdateProgress>("update://progress", (event) => {
      setState((old) => ({
        ...old,
        progress: event.payload,
        speed: event.payload.stage === "download" ? event.payload.speed_bps : null,
      }));
    });
    return () => {
      void pending.then((unlisten) => unlisten());
    };
  }, []);

  // 挂载时查一次
  useEffect(() => {
    if (autoCheck) void check();
  }, [autoCheck, check]);

  // 应用开着期间的定时复查
  useEffect(() => {
    if (typeof autoCheck !== "number" || autoCheck <= 0) return;
    const intervalMs = autoCheck * 60_000;
    let lastCheckAt = Date.now();

    const runIfVisible = () => {
      if (document.visibilityState !== "visible") return;
      lastCheckAt = Date.now();
      void check();
    };

    const timer = setInterval(runIfVisible, intervalMs);
    const onVisibility = () => {
      if (document.visibilityState !== "visible") return;
      if (Date.now() - lastCheckAt < intervalMs) return;
      runIfVisible();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [autoCheck, check]);

  return { ...state, check, install };
}
