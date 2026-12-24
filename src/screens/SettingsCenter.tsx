import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Text } from "../lib/alias";
import {
  RiAddLine,
  RiCheckLine,
  RiCheckboxCircleLine,
  RiDeleteBinLine,
  RiEditLine,
  RiEyeLine,
  RiEyeOffLine,
  RiRefreshLine,
  RiSendPlaneLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Checkbox } from "@/components/base/checkbox/checkbox";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Input } from "@/components/base/input/input";
import { Label } from "@/components/base/input/label";
import { Notification } from "@/components/base/notification/notification";
import { SearchField } from "@/components/base/search-field/search-field";
import { Select, SelectItem } from "@/components/base/select/select";
import { Switch } from "@/components/base/switch/switch";
import { Tabs, TabList, Tab, TabPanel } from "@/components/base/tabs/tabs";
import { UpdatePanel } from "../components/UpdatePanel";
import { SetupFetchForm, SetupForm } from "./SetupScreen";
import { cx } from "@/utils/cx";
import {
  settingsAdminPasswordStatus,
  settingsAddNamed,
  settingsClearAdminPassword,
  settingsDeleteUser,
  settingsRemoveNamed,
  settingsSaveApiToken,
  settingsSaveFeatures,
  settingsSaveNotification,
  settingsSaveUser,
  settingsSetAdminPassword,
  settingsSnapshot,
  settingsTestNotification,
} from "../lib/api";
import type {
  AdminPasswordStatus,
  FeatureSettingsView,
  LineNotificationView,
  SettingsSnapshot,
  UserFilter,
  UserRecord,
} from "../lib/types";

const splitList = (value: Text) =>
  value
    .split(/[,，、\s]+/)
    .map((part) => part.trim())
    .filter(Boolean);

const joinList = (values: Text[]) => values.join(",");

/** 角色 / 部门共用的「列表 + 新增 + 删除」面板。 */
function NamedManager({
  title,
  items,
  onAdd,
  onRemove,
  busy,
}: {
  title: Text;
  items: Text[];
  onAdd: (name: Text) => Promise<void>;
  onRemove: (name: Text) => Promise<void>;
  busy: boolean;
}) {
  const [draft, setDraft] = useState<Text>("");
  const [selected, setSelected] = useState<Text | null>(null);

  return (
    <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_320px] gap-3">
      <div className="min-h-0 overflow-y-auto rounded-xl border border-separator-border bg-background-primary-default p-2">
        <div className="flex items-center justify-between px-2 py-1 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
          <span>共 {items.length} 个{title}</span>
          <span>点击选中后可在右侧删除</span>
        </div>
        <ul className="space-y-1">
          {items.map((item) => (
            <li key={item}>
              <button
                type="button"
                onClick={() => setSelected(item)}
                className={cx("flex w-full items-center justify-between rounded-lg px-3 py-1.5 text-left text-body-2-regular transition-colors  leading-normal tracking-normal", selected === item
                    ? "bg-background-tertiary-default text-text-primary"
                    : "text-text-secondary hover:bg-background-secondary-hover")}
              >
                <span className="truncate">{item}</span>
                {selected === item ? <RiCheckboxCircleLine className="size-4 text-accent-500" /> : null}
              </button>
            </li>
          ))}
        </ul>
      </div>

      <div className="flex flex-col gap-3 rounded-xl border border-separator-border bg-background-primary-default p-4">
        <div className="text-xs font-semibold text-text-secondary">管理{title}列表</div>
        <Input
          aria-label={`新的${title}`}
          placeholder={`输入新的${title}...`}
          value={draft}
          onChange={setDraft}
          onKeyDown={(event) => {
            if (event.key === "Enter" && draft.trim()) {
              onAdd(draft.trim()).then(() => setDraft(""));
            }
          }}
        />
        <Button
          variant="primary"
          size="small"
          leadingIcon={RiAddLine}
          disabled={busy || !draft.trim()}
          onClick={() => onAdd(draft.trim()).then(() => setDraft(""))}
        >
          添加{title}
        </Button>
        <Button
          variant="secondary"
          size="small"
          leadingIcon={RiDeleteBinLine}
          disabled={busy || !selected}
          onClick={() => selected && onRemove(selected)}
        >
          删除选中{title}
        </Button>
        <p className="mt-auto text-caption-2-regular leading-relaxed text-text-secondary tracking-normal">
          名称唯一；删除已被用户或工单引用的{title}可能失败，失败原因会显示在右上角提示里。
        </p>
      </div>
    </div>
  );
}

/** 通知配置面板：按产线配置钉钉 / 企业微信 Webhook 与测试发送（Secret 脱敏，留空保持不变）。 */
function NotificationManager({
  adminToken,
  departments,
  items,
  onSaved,
  onFlash,
}: {
  adminToken: number;
  departments: Text[];
  items: LineNotificationView[];
  onSaved: (next: LineNotificationView) => void;
  onFlash: (tone: "ok" | "error", text: Text) => void;
}) {
  const [lineName, setLineName] = useState<Text>(() => departments[0] ?? items[0]?.line_name ?? "");
  const [notifyType, setNotifyType] = useState<Text>("wechat_work");
  const [dingWebhook, setDingWebhook] = useState<Text>("");
  const [dingSecret, setDingSecret] = useState<Text>("");
  const [clearSecret, setClearSecret] = useState(false);
  const [wechatWebhook, setWechatWebhook] = useState<Text>("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);

  const lineOptions = useMemo(() => {
    const merged = new Set<Text>(departments);
    for (const item of items) merged.add(item.line_name);
    return [...merged];
  }, [departments, items]);

  useEffect(() => {
    if (!lineName && lineOptions.length > 0) {
      setLineName(lineOptions[0]);
    }
  }, [lineName, lineOptions]);

  const currentSaved = useMemo(
    () => items.find((item) => item.line_name === lineName) ?? null,
    [items, lineName],
  );

  useEffect(() => {
    setNotifyType(currentSaved?.notification_type || "wechat_work");
    setDingWebhook(currentSaved?.dingtalk_webhook || "");
    setWechatWebhook(currentSaved?.wechat_work_webhook || "");
    setDingSecret("");
    setClearSecret(false);
    // 只跟随 currentSaved（它由 items+lineName 派生，lineName 变化必然带动它）
  }, [currentSaved]);

  const buildPayload = () => ({
    line_name: lineName,
    notification_type: notifyType,
    dingtalk_webhook: dingWebhook.trim(),
    dingtalk_secret: dingSecret.trim() ? dingSecret.trim() : null,
    clear_dingtalk_secret: clearSecret,
    wechat_work_webhook: wechatWebhook.trim(),
  });

  const handleSave = async () => {
    setSaving(true);
    try {
      const updated = await settingsSaveNotification(adminToken, buildPayload());
      onSaved(updated);
      setDingSecret("");
      setClearSecret(false);
      onFlash("ok", `已保存产线「${lineName}」的通知配置`);
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleTest = async () => {
    setTesting(true);
    try {
      const msg = await settingsTestNotification(adminToken, buildPayload());
      onFlash("ok", msg);
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setTesting(false);
    }
  };

  const dingEnabled = notifyType === "dingtalk" || notifyType === "both";
  const wechatEnabled = notifyType === "wechat_work" || notifyType === "both";

  return (
    <div className="h-full min-h-0 overflow-y-auto">
      <div className="max-w-2xl space-y-4 rounded-xl border border-separator-border bg-background-primary-default p-5">
        <div>
          <h3 className="text-sm font-semibold text-text-primary">产线通知机器人配置</h3>
          <p className="mt-1 text-xs text-text-secondary">
            仅允许官方 HTTPS Webhook 域名（oapi.dingtalk.com / qyapi.weixin.qq.com）。钉钉加签 Secret 仅在提交新值或勾选清空时变更。
          </p>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div className="flex flex-col gap-1.5">
            <Label>产线（部门）</Label>
            <Select
              aria-label="选择产线"
              selectedKey={lineName || null}
              onSelectionChange={(key) => setLineName(key == null ? "" : String(key))}
              size="sm"
              triggerClassName="min-h-8"
              placeholder="请选择产线"
            >
              {lineOptions.map((dept) => (
                <SelectItem key={dept} id={dept}>
                  {dept}
                </SelectItem>
              ))}
            </Select>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label>通知类型</Label>
            <Select
              aria-label="选择通知类型"
              selectedKey={notifyType}
              onSelectionChange={(key) => setNotifyType(String(key ?? "wechat_work"))}
              size="sm"
              triggerClassName="min-h-8"
            >
              <SelectItem id="dingtalk">仅钉钉通知</SelectItem>
              <SelectItem id="wechat_work">仅企业微信通知</SelectItem>
              <SelectItem id="both">钉钉 + 企业微信</SelectItem>
            </Select>
          </div>
        </div>

        <div className="space-y-3 rounded-lg border border-separator-border bg-background-secondary-default p-4">
          <div className="text-xs font-semibold text-accent-300">
            钉钉机器人 {dingEnabled ? "（当前通道已启用）" : "（未启用，可预填）"}
          </div>
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            钉钉 Webhook
            <Input
              aria-label="钉钉 Webhook"
              placeholder="https://oapi.dingtalk.com/robot/send?access_token=..."
              value={dingWebhook}
              onChange={setDingWebhook}
            />
          </span>
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            钉钉 Secret（加签密钥，可选）
            <Input
              aria-label="钉钉 Secret"
              type="password"
              isDisabled={clearSecret}
              placeholder={
                currentSaved?.dingtalk_secret_set
                  ? `已设置（${currentSaved.dingtalk_secret_hint ?? "****"}），留空保持不变`
                  : "未设置，输入以启用加签"
              }
              value={dingSecret}
              onChange={setDingSecret}
            />
          </span>
          {currentSaved?.dingtalk_secret_set ? (
            <Checkbox size="sm" isSelected={clearSecret} onChange={setClearSecret}>
              清空已保存的钉钉 Secret
            </Checkbox>
          ) : null}
        </div>

        <div className="space-y-3 rounded-lg border border-separator-border bg-background-secondary-default p-4">
          <div className="text-xs font-semibold text-status-lime-text">
            企业微信机器人 {wechatEnabled ? "（当前通道已启用）" : "（未启用，可预填）"}
          </div>
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            企业微信 Webhook
            <Input
              aria-label="企业微信 Webhook"
              placeholder="https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..."
              value={wechatWebhook}
              onChange={setWechatWebhook}
            />
          </span>
        </div>

        <div className="flex items-center gap-2 pt-1">
          <Button
            variant="primary"
            size="small"
            leadingIcon={RiCheckLine}
            disabled={saving || testing || !lineName}
            onClick={handleSave}
          >
            {saving ? "保存中..." : "保存通知配置"}
          </Button>
          <Button
            variant="secondary"
            size="small"
            leadingIcon={RiSendPlaneLine}
            disabled={saving || testing || !lineName}
            onClick={handleTest}
          >
            {testing ? "发送中..." : "发送测试通知"}
          </Button>
        </div>
      </div>
    </div>
  );
}

const DEFAULT_FEATURES: FeatureSettingsView = {
  video_review_enabled: true,
  video_post_review_enabled: true,
  art_post_review_enabled: true,
  product_dir_blocked_keywords: "",
  api_token_set: false,
  api_token_hint: null,
};

/** 管理员密码面板：把密码存进数据库（PBKDF2 摘要），支持在线修改与回退到 .env。 */
function AdminPasswordPanel({
  adminToken,
  onFlash,
}: {
  adminToken: number;
  onFlash: (tone: "ok" | "error", text: Text) => void;
}) {
  const [status, setStatus] = useState<AdminPasswordStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [saving, setSaving] = useState(false);
  const [clearing, setClearing] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setStatus(await settingsAdminPasswordStatus(adminToken));
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [adminToken, onFlash]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const handleSave = async () => {
    const trimmed = password.trim();
    if (!trimmed) {
      onFlash("error", "请先输入新密码");
      return;
    }
    if (trimmed.length < 6) {
      onFlash("error", "新密码至少 6 位");
      return;
    }
    if (trimmed !== confirm.trim()) {
      onFlash("error", "两次输入的密码不一致");
      return;
    }
    setSaving(true);
    try {
      const next = await settingsSetAdminPassword(adminToken, trimmed, confirm.trim());
      setStatus(next);
      setPassword("");
      setConfirm("");
      onFlash("ok", "管理员密码已保存到数据库");
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleClear = async () => {
    setClearing(true);
    try {
      const next = await settingsClearAdminPassword(adminToken);
      setStatus(next);
      onFlash(
        "ok",
        next.env_configured
          ? "已清除数据库密码，登录回退到 .env 的 ADMIN_PASSWORD"
          : "已清除数据库密码；.env 也没有配置，管理员登录已无人可用",
      );
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setClearing(false);
    }
  };

  const sourceLabel = (() => {
    if (!status) return loading ? "读取中..." : "未知";
    if (status.source === "database") return "数据库（优先）";
    if (status.source === "env") return ".env 回退";
    return "未配置";
  })();

  return (
    <section className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-5">
      <div className="flex items-center justify-between">
        <span className="text-sm font-semibold text-accent-500">管理员密码</span>
        <span
          className={cx(
            "font-mono text-caption-2-regular tracking-normal leading-normal",
            status?.configured ? "text-text-secondary" : "text-text-error-primary",
          )}
        >
          当前生效：{sourceLabel}
        </span>
      </div>
      <p className="text-xs text-text-secondary">
        密码以 PBKDF2-SHA256 摘要存进数据库的 <code>app_system_settings</code>，不存明文、不回显。
        库里有值时登录优先用库里的密码；清除后回退到 <code>.env</code> 的 <code>ADMIN_PASSWORD</code>。
      </p>

      {status ? (
        <div className="flex flex-wrap gap-x-6 gap-y-1 text-[11px] text-text-secondary">
          <span>数据库：{status.stored_in_db ? "已设置" : "未设置"}</span>
          <span>.env：{status.env_configured ? "已配置" : "未配置"}</span>
        </div>
      ) : null}

      <div className="flex items-end gap-2">
        <div className="flex-1">
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            新密码
            <Input
              aria-label="管理员新密码"
              type={showPassword ? "text" : "password"}
              placeholder="至少 6 位"
              value={password}
              onChange={setPassword}
            />
          </span>
        </div>
        <div className="flex-1">
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            确认新密码
            <Input
              aria-label="确认管理员新密码"
              type={showPassword ? "text" : "password"}
              placeholder="再输入一次"
              value={confirm}
              onChange={setConfirm}
            />
          </span>
        </div>
      </div>

      <div className="flex items-center gap-2">
        <Button
          variant="primary"
          size="small"
          leadingIcon={RiCheckLine}
          disabled={saving || !password.trim()}
          onClick={handleSave}
        >
          {saving ? "保存中..." : "保存到数据库"}
        </Button>
        <Button
          variant="secondary"
          size="small"
          className="shadow-none"
          onClick={() => setShowPassword((prev) => !prev)}
        >
          {showPassword ? "隐藏" : "显示"}
        </Button>
        <Button
          variant="secondary"
          size="small"
          className="shadow-none"
          disabled={clearing || !status?.stored_in_db}
          onClick={handleClear}
        >
          {clearing ? "清除中..." : "清除数据库密码"}
        </Button>
      </div>
    </section>
  );
}

/** 功能设置面板：工作流审核开关、成品目录禁止关键字与外部 API Token 更新。 */
function FeatureManager({
  adminToken,
  features,
  onUpdated,
  onFlash,
}: {
  adminToken: number;
  features: FeatureSettingsView;
  onUpdated: (next: FeatureSettingsView) => void;
  onFlash: (tone: "ok" | "error", text: Text) => void;
}) {
  const [videoReview, setVideoReview] = useState(features.video_review_enabled);
  const [videoPostReview, setVideoPostReview] = useState(features.video_post_review_enabled);
  const [artPostReview, setArtPostReview] = useState(features.art_post_review_enabled);
  const [blockedKeywords, setBlockedKeywords] = useState(features.product_dir_blocked_keywords);
  const [tokenInput, setTokenInput] = useState("");
  const [showToken, setShowToken] = useState(false);
  const [savingFeatures, setSavingFeatures] = useState(false);
  const [savingToken, setSavingToken] = useState(false);

  useEffect(() => {
    setVideoReview(features.video_review_enabled);
    setVideoPostReview(features.video_post_review_enabled);
    setArtPostReview(features.art_post_review_enabled);
    setBlockedKeywords(features.product_dir_blocked_keywords);
  }, [features]);

  const handleSaveFeatures = async () => {
    setSavingFeatures(true);
    try {
      const next = await settingsSaveFeatures(adminToken, {
        video_review_enabled: videoReview,
        video_post_review_enabled: videoPostReview,
        art_post_review_enabled: artPostReview,
        product_dir_blocked_keywords: blockedKeywords,
      });
      onUpdated(next);
      onFlash("ok", "功能设置已保存");
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSavingFeatures(false);
    }
  };

  const handleSaveToken = async () => {
    const trimmed = tokenInput.trim();
    if (!trimmed) {
      onFlash("error", "请先输入新的 API Token");
      return;
    }
    setSavingToken(true);
    try {
      const next = await settingsSaveApiToken(adminToken, trimmed);
      onUpdated(next);
      setTokenInput("");
      onFlash("ok", "外部系统 API Token 已更新");
    } catch (err) {
      onFlash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSavingToken(false);
    }
  };

  return (
    <div className="h-full min-h-0 overflow-y-auto">
      <div className="max-w-2xl space-y-4 pb-4">
        <section className="space-y-4 rounded-xl border border-separator-border bg-background-primary-default p-5">
          <div className="text-sm font-semibold text-accent-500">工作流审核开关</div>

          <div className="space-y-1">
            <Switch size="sm" isSelected={videoReview} onChange={setVideoReview}>
              启用视频审核功能
            </Switch>
            <p className="pl-9 text-xs text-text-secondary">
              开启时：摄影上传素材后进入【视频审核中】，需视频审核员审核通过才可分发。关闭时：自动变为【审核通过】。
            </p>
          </div>

          <div className="space-y-1">
            <Switch size="sm" isSelected={videoPostReview} onChange={setVideoPostReview}>
              启用视频后期审核功能
            </Switch>
            <p className="pl-9 text-xs text-text-secondary">
              开启时：剪辑需先提交【视频后期审核】，审核通过后才可分发成品。关闭时：剪辑可直接分发成品。
            </p>
          </div>

          <div className="space-y-1">
            <Switch size="sm" isSelected={artPostReview} onChange={setArtPostReview}>
              启用美工后期审批功能
            </Switch>
            <p className="pl-9 text-xs text-text-secondary">
              开启时：美工分发成品先进入【美工待审批】目录，审批通过后才到运营/销售。关闭时：直达运营/销售。
            </p>
          </div>
        </section>

        <section className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-5">
          <div className="text-sm font-semibold text-accent-500">后期成品目录管控</div>
          <p className="text-xs text-text-secondary">
            美工 / 剪辑选择「成品路径」时，命中以下关键字的目录将被拒绝选择（多个关键字用英文逗号分隔，留空表示不限制）。
          </p>
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            禁止目录关键字
            <Input
              aria-label="禁止目录关键字"
              placeholder="例如：01原始素材,源文件"
              value={blockedKeywords}
              onChange={setBlockedKeywords}
            />
          </span>
          <div>
            <Button
              variant="primary"
              size="small"
              leadingIcon={RiCheckLine}
              disabled={savingFeatures}
              onClick={handleSaveFeatures}
            >
              {savingFeatures ? "保存中..." : "保存功能设置"}
            </Button>
          </div>
        </section>

        <section className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-5">
          <div className="flex items-center justify-between">
            <span className="text-sm font-semibold text-accent-500">外部系统 API 配置</span>
            <span className="font-mono text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              {features.api_token_set
                ? `当前已配置：${features.api_token_hint ?? "****"}`
                : "未在数据库配置（将使用环境变量）"}
            </span>
          </div>
          <p className="text-xs text-text-secondary">
            外部工单系统 API Token（Bearer 后的完整 JWT 字符串）。基于安全策略仅在输入新值并确认更新时覆盖，页面不回显旧明文。
          </p>
          <div className="flex items-center gap-2">
            <div className="flex-1">
              <Input
                aria-label="新的 API Token"
                type={showToken ? "text" : "password"}
                placeholder="粘贴新的 API Token"
                value={tokenInput}
                onChange={setTokenInput}
              />
            </div>
            <Button
              variant="secondary"
              size="small"
              leadingIcon={showToken ? RiEyeOffLine : RiEyeLine}
              onClick={() => setShowToken((prev) => !prev)}
            >
              {showToken ? "隐藏" : "显示"}
            </Button>
            <Button
              variant="primary"
              size="small"
              disabled={savingToken || !tokenInput.trim()}
              onClick={handleSaveToken}
            >
              {savingToken ? "更新中..." : "更新 Token"}
            </Button>
          </div>
        </section>
      </div>
    </div>
  );
}

/** 系统设置：角色 / 部门 / 用户 / 通知配置 / 功能设置。 */
export function SettingsCenter({ adminToken }: { adminToken: number }) {
  const [snapshot, setSnapshot] = useState<SettingsSnapshot>({
    roles: [],
    departments: [],
    users: [],
    notifications: [],
    features: DEFAULT_FEATURES,
  });
  const [filter, setFilter] = useState<UserFilter>({ name: "", ip: "", role: "", department: "" });
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ tone: "ok" | "error"; text: Text } | null>(null);
  const [userEditor, setUserEditor] = useState<{ instance: number; user: UserRecord | null } | null>(null);
  const [editorError, setEditorError] = useState<Text | null>(null);
  const [userSaving, setUserSaving] = useState(false);
  const editorSequence = useRef(0);
  const savingInstance = useRef<number | null>(null);
  const [selectedUserId, setSelectedUserId] = useState<number | null>(null);

  const openUserEditor = (user: UserRecord | null) => {
    setUserEditor({ instance: ++editorSequence.current, user });
    setEditorError(null);
    setUserSaving(false);
  };

  const closeUserEditor = (instance: number) => {
    if (editorSequence.current !== instance) return;
    editorSequence.current += 1;
    setUserEditor(null);
    setEditorError(null);
    setUserSaving(false);
  };

  // 关闭、重开或离开页面后，旧保存请求不能更新新的编辑实例。
  useEffect(() => () => {
    editorSequence.current += 1;
  }, []);

  const flash = useCallback((tone: "ok" | "error", text: Text) => {
    setNotice({ tone, text });
    window.setTimeout(() => setNotice(null), 4000);
  }, []);

  const load = useCallback(
    async (activeFilter: UserFilter) => {
      setBusy(true);
      try {
        setSnapshot(await settingsSnapshot(adminToken, activeFilter));
      } catch (err) {
        flash("error", err instanceof Error ? err.message : String(err));
      } finally {
        setBusy(false);
      }
    },
    [adminToken, flash],
  );

  // 只在进入页面时加载一次，后续由「筛选」「重置」按钮触发；
  // filter/load 故意不进依赖，否则改筛选会立即重载、与按钮触发重复
  // biome-ignore lint/correctness/useExhaustiveDependencies: 挂载时只加载一次
  useEffect(() => {
    load(filter);
  }, []);

  const addNamed = async (kind: "role" | "department", name: Text) => {
    setBusy(true);
    try {
      await settingsAddNamed(adminToken, kind, name);
      flash("ok", `已添加${kind === "role" ? "角色" : "部门"}：${name}`);
      await load(filter);
    } catch (err) {
      flash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const removeNamed = async (kind: "role" | "department", name: Text) => {
    setBusy(true);
    try {
      const ok = await settingsRemoveNamed(adminToken, kind, name);
      flash(ok ? "ok" : "error", ok ? `已删除${name}` : `删除${name}失败：未找到该记录`);
      await load(filter);
    } catch (err) {
      flash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const saveUser = async (payload: {
    id: number | null;
    ip: Text;
    name: Text;
    role: Text;
    department: Text;
  }) => {
    const instance = userEditor?.instance;
    if (instance === undefined || editorSequence.current !== instance || savingInstance.current === instance) return;
    savingInstance.current = instance;
    setUserSaving(true);
    setEditorError(null);
    try {
      const ok = await settingsSaveUser(adminToken, payload);
      if (editorSequence.current !== instance) return;
      if (!ok) {
        setEditorError("保存失败：用户可能已被删除");
        return;
      }
      flash("ok", payload.id ? "用户已更新" : "用户已新增");
      closeUserEditor(instance);
      await load(filter);
    } catch (err) {
      if (editorSequence.current === instance) {
        setEditorError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (savingInstance.current === instance) savingInstance.current = null;
      if (editorSequence.current === instance) setUserSaving(false);
    }
  };

  const deleteUser = async (user: UserRecord) => {
    if (!window.confirm(`确认删除用户「${user.name}（${user.ip}）」？`)) return;
    setBusy(true);
    try {
      const ok = await settingsDeleteUser(adminToken, user.id);
      flash(ok ? "ok" : "error", ok ? `已删除用户 ${user.name}` : "删除失败：用户可能已不存在");
      setSelectedUserId(null);
      await load(filter);
    } catch (err) {
      flash("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const selectedUser = useMemo(
    () => snapshot.users.find((user) => user.id === selectedUserId) ?? null,
    [snapshot.users, selectedUserId],
  );

  return (
    <div className="relative flex h-full min-h-0 flex-col gap-3">
      {notice ? (
        <div
          className={cx("absolute right-0 top-0 z-20 rounded-lg border px-3 py-1.5 text-xs shadow-lg ", notice.tone === "ok"
              ? "border-status-lime-text/40 bg-status-lime-background text-status-lime-text"
              : "border-status-rose-text/40 bg-status-rose-background text-text-error-primary")}
        >
          {notice.text}
        </div>
      ) : null}

      <Tabs defaultSelectedKey="roles" className="flex h-full min-h-0 flex-col">
        <TabList aria-label="系统设置" className="mb-3 flex-none">
          <Tab id="roles">角色管理</Tab>
          <Tab id="departments">部门管理</Tab>
          <Tab id="users">用户管理</Tab>
          <Tab id="notifications">通知配置</Tab>
          <Tab id="features">功能设置</Tab>
          <Tab id="security">安全设置</Tab>
          <Tab id="connection">连接配置</Tab>
          <Tab id="update">软件更新</Tab>
        </TabList>

        <TabPanel id="roles" className="min-h-0 flex-1">
          <NamedManager
            title="角色"
            items={snapshot.roles}
            busy={busy}
            onAdd={(name) => addNamed("role", name)}
            onRemove={(name) => removeNamed("role", name)}
          />
        </TabPanel>

        <TabPanel id="departments" className="min-h-0 flex-1">
          <NamedManager
            title="部门"
            items={snapshot.departments}
            busy={busy}
            onAdd={(name) => addNamed("department", name)}
            onRemove={(name) => removeNamed("department", name)}
          />
        </TabPanel>

        <TabPanel id="users" className="flex min-h-0 flex-1 flex-col gap-3">
          <div className="rounded-xl border border-separator-border bg-background-primary-default px-4 py-3">
            <div className="flex flex-wrap items-end gap-3">
              {(
                [
                  ["name", "姓名"],
                  ["ip", "IP"],
                  ["role", "角色"],
                  ["department", "部门"],
                ] as const
              ).map(([key, label]) => (
                <span key={key} className="flex flex-col gap-1 text-[11px] text-text-secondary">
                  {label}
                  <SearchField
                    aria-label={label}
                    placeholder={`输入${label}筛选...`}
                    size="small"
                    shape="rounded"
                    value={filter[key]}
                    onChange={(value) => setFilter({ ...filter, [key]: value })}
                    onSubmit={() => load(filter)}
                    className="w-[170px]"
                  />
                </span>
              ))}
              <div className="ml-auto flex items-center gap-2">
                <Button variant="primary" size="small" disabled={busy} onClick={() => load(filter)}>
                  筛选
                </Button>
                <Button
                  variant="secondary"
                  size="small"
                  disabled={busy}
                  onClick={() => {
                    const empty: UserFilter = { name: "", ip: "", role: "", department: "" };
                    setFilter(empty);
                    load(empty);
                  }}
                >
                  重置
                </Button>
                <Button
                  variant="ghost"
                  size="small"
                  leadingIcon={RiRefreshLine}
                  disabled={busy}
                  onClick={() => load(filter)}
                >
                  刷新
                </Button>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <Button variant="primary" size="small" leadingIcon={RiAddLine} onClick={() => openUserEditor(null)}>
              新增用户
            </Button>
            <Button
              variant="secondary"
              size="small"
              leadingIcon={RiEditLine}
              disabled={!selectedUser}
              onClick={() => selectedUser && openUserEditor(selectedUser)}
            >
              编辑用户
            </Button>
            <Button
              variant="secondary"
              size="small"
              leadingIcon={RiDeleteBinLine}
              disabled={!selectedUser}
              onClick={() => selectedUser && deleteUser(selectedUser)}
            >
              删除用户
            </Button>
            <span className="ml-auto text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              共 {snapshot.users.length} 个用户 · 双击行可直接编辑
            </span>
          </div>

          <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-separator-border bg-background-primary-default">
            <table className="w-full table-fixed border-collapse text-body-2-regular [&_th]:whitespace-nowrap [&_td]:overflow-hidden tracking-normal leading-normal">
              <thead className="sticky top-0 z-10 bg-background-secondary-default">
                <tr className="text-left text-xs font-semibold text-text-secondary">
                  <th className="w-[64px] px-3 py-2">ID</th>
                  <th className="w-[150px] px-3 py-2">内网IP</th>
                  <th className="w-[120px] px-3 py-2">姓名</th>
                  <th className="px-3 py-2">角色</th>
                  <th className="px-3 py-2">部门</th>
                </tr>
              </thead>
              <tbody>
                {snapshot.users.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="px-4 py-10 text-center text-xs text-text-secondary">
                      {busy ? "正在加载用户..." : "没有符合条件的用户"}
                    </td>
                  </tr>
                ) : null}
                {snapshot.users.map((user) => (
                  <tr
                    key={user.id}
                    onClick={() => setSelectedUserId(user.id)}
                    onDoubleClick={() => openUserEditor(user)}
                    className={cx("wms-table-row cursor-default border-t border-separator-border hover:bg-background-secondary-hover ", selectedUserId === user.id ? "bg-background-secondary-hover" : "")}
                  >
                    <td className="truncate px-3 font-mono text-xs text-text-secondary">{user.id}</td>
                    <td className="truncate px-3 font-mono text-xs text-accent-300">{user.ip}</td>
                    <td className="truncate px-3 text-text-primary">{user.name}</td>
                    <td className="truncate px-3 text-text-secondary" title={user.role}>
                      {user.role || "--"}
                    </td>
                    <td className="truncate px-3 text-text-secondary" title={user.department}>
                      {user.department || "--"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </TabPanel>

        <TabPanel id="notifications" className="min-h-0 flex-1">
          <NotificationManager
            adminToken={adminToken}
            departments={snapshot.departments}
            items={snapshot.notifications ?? []}
            onSaved={(saved) =>
              setSnapshot((prev) => {
                const list = prev.notifications ?? [];
                const idx = list.findIndex((item) => item.line_name === saved.line_name);
                const notifications =
                  idx >= 0
                    ? list.map((item, i) => (i === idx ? saved : item))
                    : [...list, saved].sort((a, b) => a.line_name.localeCompare(b.line_name));
                return { ...prev, notifications };
              })
            }
            onFlash={flash}
          />
        </TabPanel>

        <TabPanel id="features" className="min-h-0 flex-1">
          <FeatureManager
            adminToken={adminToken}
            features={snapshot.features ?? DEFAULT_FEATURES}
            onUpdated={(features) => setSnapshot((prev) => ({ ...prev, features }))}
            onFlash={flash}
          />
        </TabPanel>

        <TabPanel id="security" className="min-h-0 flex-1">
          <div className="max-w-2xl space-y-4 pb-4">
            <AdminPasswordPanel adminToken={adminToken} onFlash={flash} />
          </div>
        </TabPanel>

        <TabPanel id="connection" className="min-h-0 flex-1">
          <div className="max-w-2xl space-y-4 pb-4">
            <section className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-5">
              <div className="text-sm font-medium text-text-primary">连接配置</div>
              <SetupFetchForm />
              <details className="border-t border-separator-border pt-3">
                <summary className="cursor-pointer text-xs text-text-secondary">
                  配置地址拉不到？手动填写
                </summary>
                <div className="mt-3">
                  <SetupForm compact />
                </div>
              </details>
            </section>
          </div>
        </TabPanel>

        <TabPanel id="update" className="min-h-0 flex-1">
          <div className="max-w-2xl space-y-4 pb-4">
            <UpdatePanel />
          </div>
        </TabPanel>
      </Tabs>

      {userEditor && (
        <UserEditor
          key={userEditor.instance}
          user={userEditor.user}
          roles={snapshot.roles}
          departments={snapshot.departments}
          busy={userSaving}
          error={editorError}
          onCancel={() => closeUserEditor(userEditor.instance)}
          onSave={saveUser}
        />
      )}
    </div>
  );
}

/** 用户编辑弹层：角色/部门以「点击加入 / 点击移除」的标签形式编辑，保存时写回逗号串。 */
function UserEditor({
  user,
  roles,
  departments,
  busy,
  error,
  onCancel,
  onSave,
}: {
  user: UserRecord | null;
  roles: Text[];
  departments: Text[];
  busy: boolean;
  error: Text | null;
  onCancel: () => void;
  onSave: (payload: { id: number | null; ip: Text; name: Text; role: Text; department: Text }) => void;
}) {
  const [ip, setIp] = useState<Text>(user?.ip ?? "");
  const [name, setName] = useState<Text>(user?.name ?? "");
  const [roleList, setRoleList] = useState<Text[]>(() => splitList(user?.role ?? ""));
  const [deptList, setDeptList] = useState<Text[]>(() => splitList(user?.department ?? ""));
  const errorRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!error) return;
    errorRef.current?.focus({ preventScroll: true });
    errorRef.current?.scrollIntoView({ block: "nearest" });
  }, [error]);

  const toggle = (list: Text[], setList: (next: Text[]) => void, value: Text) => {
    setList(list.includes(value) ? list.filter((item) => item !== value) : [...list, value]);
  };

  const chipRow = (
    title: Text,
    options: Text[],
    list: Text[],
    setList: (next: Text[]) => void,
  ) => (
    <div className="mt-3">
      <div className="text-[11px] text-text-secondary tracking-normal">
        {title}（已选 {list.length}）— 点击右侧标签加入
      </div>
      <div className="mt-1.5 flex flex-wrap gap-1.5">
        {options.length === 0 ? (
          <span className="text-[11px] text-text-secondary tracking-normal">暂无可选项</span>
        ) : null}
        {options.map((option) => {
          const active = list.includes(option);
          return (
            <button
              key={option}
              type="button"
              onClick={() => toggle(list, setList, option)}
              className={cx("rounded-md border px-2 py-0.5 text-[12px] tracking-normal transition-colors ", active
                  ? "border-accent-500 bg-accent-500/20 text-accent-300"
                  : "border-border-button-default bg-background-tertiary-default text-text-secondary hover:text-text-primary")}
            >
              {option}
            </button>
          );
        })}
      </div>
      {list.length > 0 ? (
        <div className="mt-2 rounded-md border border-border-button-default bg-background-secondary-default px-2 py-1 font-mono text-[11px] text-text-secondary tracking-normal">
          {joinList(list)}
        </div>
      ) : null}
    </div>
  );

  return (
    <Modal isOpen onOpenChange={(open) => !open && onCancel()} size="lg" aria-label={user ? "编辑用户" : "新增用户"}>
      {({ close }) => (
        <>
          <ModalHeader
            title={user ? `编辑用户 #${user.id}` : "新增用户"}
            description="内网 IP 用于识别登录身份；角色与部门可多选，保存时以逗号分隔写入"
            closeLabel="关闭"
          />
          <ModalBody>
            <div className="space-y-4">
              {error ? (
                <Notification
                  ref={errorRef}
                  tabIndex={-1}
                  status="error"
                  title="保存失败"
                  description={error}
                  dismissible={false}
                  className="whitespace-pre-wrap [overflow-wrap:anywhere] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                />
              ) : null}
              <div className="grid grid-cols-2 gap-3">
                <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
                  内网 IP
                  <Input aria-label="内网 IP" placeholder="例如 192.168.0.107" value={ip} onChange={setIp} />
                </span>
                <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
                  姓名
                  <Input aria-label="姓名" placeholder="请输入姓名" value={name} onChange={setName} />
                </span>
              </div>

              {chipRow("角色", roles, roleList, setRoleList)}
              {chipRow("部门", departments, deptList, setDeptList)}
            </div>
          </ModalBody>
          <ModalFooter className="wms-modal-footer">
            <Button variant="secondary" size="small" onClick={close}>
              取消
            </Button>
            <Button
              variant="primary"
              size="small"
              disabled={busy}
              onClick={() =>
                onSave({
                  id: user?.id ?? null,
                  ip: ip.trim(),
                  name: name.trim(),
                  role: joinList(roleList),
                  department: joinList(deptList),
                })
              }
            >
              {busy ? "保存中..." : "保存"}
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}
