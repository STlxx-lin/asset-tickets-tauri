import { useState } from "react";
import { Button } from "@/components/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { useUpdater } from "../lib/useUpdater";
import { updateProgressText } from "../lib/format";

/** 应用开着时每多少分钟自动复查一次更新（窗口不可见时不查）。 */
const AUTO_CHECK_MINUTES = 30;

/**
 * 更新提示：启动时查一次，之后应用开着也每 30 分钟复查一次；有新版本才弹。
 *
 * 「稍后」只对当前这个版本生效：之后又发了更新的版本，会再弹一次。
 *
 * 检查失败（离线、镜像全挂）不弹窗：不该被一个网络问题打扰，
 * 想看具体原因去设置页点「检查更新」。
 */
export function UpdatePrompt() {
  const { result, installing, progress, install } = useUpdater(AUTO_CHECK_MINUTES);
  /** 用户点「稍后」的那个版本号；null = 还没忽略过。 */
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);

  if (!result?.available || result.version === dismissedVersion) return null;

  const percent =
    progress?.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;

  return (
    <Modal
      isOpen
      onOpenChange={(open) => {
        if (!open) setDismissedVersion(result.version);
      }}
      size="sm"
    >
      {({ close }) => (
        <>
          <ModalHeader
            title={`发现新版本 ${result.version}`}
            description={`当前版本 ${result.current_version}`}
            closeLabel="关闭"
          />
          <ModalBody>
            {result.notes ? (
              <div className="max-h-48 overflow-auto rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2 text-xs whitespace-pre-wrap text-text-secondary">
                {result.notes}
              </div>
            ) : (
              <div className="text-xs text-text-secondary">本次更新没有附带说明。</div>
            )}
            {installing ? (
              <div className="mt-3 space-y-1.5">
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
                  <div
                    className="h-full rounded-full bg-accent-500 transition-[width]"
                    style={{ width: `${percent ?? 30}%` }}
                  />
                </div>
                <div className="text-xs text-text-secondary">
                  {updateProgressText(progress, percent)}
                </div>
              </div>
            ) : null}
          </ModalBody>
          <ModalFooter>
            <Button
              variant="secondary"
              size="small"
              type="button"
              disabled={installing}
              onClick={() => {
                close();
                setDismissedVersion(result.version);
              }}
            >
              稍后
            </Button>
            <Button
              variant="primary"
              size="small"
              type="button"
              disabled={installing}
              onClick={() => void install()}
            >
              {installing ? "安装中..." : "立即更新"}
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}
