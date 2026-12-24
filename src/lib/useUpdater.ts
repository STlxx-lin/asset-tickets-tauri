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
  /** 实时下载速度（字节/秒），由相邻两次进度事件算出来；拿不到时为 null。 */
  speed: number | null;
}

export interface UpdaterApi extends UpdaterState {
  check: () => Promise<void>;
  install: () => Promise<void>;
}

/**
 * 更新检查 / 安装的状态机。下载进度由 Rust 侧 `update://progress` 事件推送。
 *
 * `autoCheck` 只在挂载时查一次：检查失败（离线、镜像全挂）不弹窗，
 * 用户在设置页手动点「检查更新」才看到具体原因。
 */
export function useUpdater(autoCheck = false): UpdaterApi {
  const [state, setState] = useState<UpdaterState>({
    checking: false,
    installing: false,
    result: null,
    error: null,
    progress: null,
    speed: null,
  });
  const lastSample = useRef<{ bytes: number; at: number } | null>(null);

  const check = useCallback(async () => {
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
    }
  }, []);

  const install = useCallback(async () => {
    lastSample.current = null;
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
    }
  }, []);

  useEffect(() => {
    if (!isTauri) return;
    const pending = listen<UpdateProgress>("update://progress", (event) => {
      const now = Date.now();
      const prev = lastSample.current;
      // 事件是节流过的（约 200ms 一次），够算速度；间隔为 0 时不算，避免除零。
      const speed =
        prev && now > prev.at
          ? Math.max(0, ((event.payload.downloaded - prev.bytes) * 1000) / (now - prev.at))
          : null;
      lastSample.current = { bytes: event.payload.downloaded, at: now };
      setState((old) => ({
        ...old,
        progress: event.payload,
        speed: speed ?? old.speed,
      }));
    });
    return () => {
      void pending.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (autoCheck) void check();
  }, [autoCheck, check]);

  return { ...state, check, install };
}
