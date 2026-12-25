// Tauri 命令客户端。所有数据访问都走这里，前端不持有任何凭据。
import { Channel, invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import type {
  AdminLoginResult,
  AdminPasswordStatus,
  BootstrapResponse,
  DbSwitchOutcome,
  DbTargetView,
  DbCheckReport,
  DbFixOutcome,
  FeatureSettingsView,
  LineNotificationView,
  LogFacets,
  LogFilter,
  LogPage,
  OrderLog,
  ProcessContext,
  ProcessOutcome,
  ReviewFeedback,
  SettingsSnapshot,
  SetupArgs,
  SetupOutcome,
  SetupStatus,
  UpdateCheck,
  UserFilter,
  VersionGate,
  WorkOrderDetail,
  WorkOrderRow,
} from "./types";
import type { Text } from "./alias";

export type { FeatureSettingsView, LineNotificationView, ReviewFeedback };

/** 是否运行在 Tauri 容器里（纯浏览器 `npm run dev` 时为 false）。 */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function assertTauri(): void {
  if (!isTauri) {
    throw new Error("当前不是 Tauri 运行环境，请在 `npm run tauri dev` 中启动。");
  }
}

/** 统一包装 invoke：把 Rust 侧的错误字符串保留原样抛给调用方。 */
async function call<T>(cmd: Text, args?: Record<string, unknown>): Promise<T> {
  assertTauri();
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    console.error(`[invoke ${cmd}] ${message}`);
    throw new Error(message);
  }
}

export function bootstrap(): Promise<BootstrapResponse> {
  return call<BootstrapResponse>("bootstrap");
}

/**
 * 工单列表。部门范围由服务端推导：普通用户按本机 IP 反查本人部门，
 * 管理员（带有效 adminToken）返回全部部门。`departments` 仅为兼容旧调用保留。
 */
export function fetchWorkOrders(departments: Text[], adminToken?: number): Promise<WorkOrderRow[]> {
  return call<WorkOrderRow[]>("work_orders", { departments, adminToken: adminToken ?? null });
}

export function fetchWorkOrderDetail(orderId: Text): Promise<WorkOrderDetail | null> {
  return call<WorkOrderDetail | null>("work_order_detail", { orderId });
}

/** 最近操作记录。传 userName 时只返回该用户自己的记录（普通用户），管理员传 null 看全部。 */
export function fetchRecentLogs(limit = 100, userName: Text | null = null): Promise<OrderLog[]> {
  return call<OrderLog[]>("recent_logs", { limit, userName });
}

export function adminLogin(adminPass: Text): Promise<AdminLoginResult> {
  return call<AdminLoginResult>("admin_login", { payload: { adminPw: adminPass } });
}

/** 页面刷新后重新认领管理员会话。 */
export function resumeAdmin(token: number): Promise<AdminLoginResult> {
  return call<AdminLoginResult>("resume_admin", { token });
}

/** 注销管理员会话（Rust 侧清空）。 */
export function adminLogout(): Promise<void> {
  return call<void>("admin_logout");
}

export interface LogQuery {
  adminToken: number;
  filter: LogFilter;
  limit: number;
  offset: number;
}

export function logFacets(): Promise<LogFacets> {
  return call<LogFacets>("log_facets");
}

/** 数据库检查（仅管理员，只读）。 */
export function dbCheck(adminToken: number): Promise<DbCheckReport> {
  return call<DbCheckReport>("db_check", { args: { adminToken } });
}

/**
 * 数据库修复（仅管理员）：只做结构修复，key 必须是后端白名单里的四个值之一。
 * audit_table / edit_product_path / logs_order_time_index / logs_action_time_index
 */
export function dbFix(adminToken: number, key: Text): Promise<DbFixOutcome> {
  return call<DbFixOutcome>("db_fix", { args: { adminToken, key } });
}

export function fetchLogPage(query: LogQuery): Promise<LogPage> {
  return call<LogPage>("log_page", { args: query });
}

export function settingsSnapshot(adminToken: number, filter: UserFilter): Promise<SettingsSnapshot> {
  return call<SettingsSnapshot>("settings_snapshot", { args: { adminToken, filter } });
}

export function settingsAddNamed(adminToken: number, kind: "role" | "department", name: Text): Promise<void> {
  return call<void>("settings_add_named", { args: { adminToken, kind, name } });
}

export function settingsRemoveNamed(adminToken: number, kind: "role" | "department", name: Text): Promise<boolean> {
  return call<boolean>("settings_remove_named", { args: { adminToken, kind, name } });
}

export function settingsSaveUser(
  adminToken: number,
  user: { id: number | null; ip: Text; name: Text; role: Text; department: Text },
): Promise<boolean> {
  return call<boolean>("settings_save_user", { args: { adminToken, ...user } });
}

export function settingsDeleteUser(adminToken: number, id: number): Promise<boolean> {
  return call<boolean>("settings_delete_user", { args: { adminToken, id } });
}

export interface SaveNotificationPayload {
  line_name: Text;
  notification_type: Text;
  dingtalk_webhook: Text;
  dingtalk_secret?: Text | null;
  clear_dingtalk_secret?: boolean;
  wechat_work_webhook: Text;
}

export function settingsSaveNotification(
  adminToken: number,
  payload: SaveNotificationPayload,
): Promise<LineNotificationView> {
  return call<LineNotificationView>("settings_save_notification", {
    args: { adminToken, ...payload },
  });
}

export function settingsTestNotification(
  adminToken: number,
  payload: SaveNotificationPayload,
): Promise<Text> {
  return call<Text>("settings_test_notification", {
    args: { adminToken, ...payload },
  });
}

export interface SaveFeaturesPayload {
  video_review_enabled: boolean;
  video_post_review_enabled: boolean;
  art_post_review_enabled: boolean;
  product_dir_blocked_keywords: Text;
}

export function settingsSaveFeatures(
  adminToken: number,
  payload: SaveFeaturesPayload,
): Promise<FeatureSettingsView> {
  return call<FeatureSettingsView>("settings_save_features", {
    args: { adminToken, ...payload },
  });
}

export function settingsSaveApiToken(
  adminToken: number,
  api_token: Text,
): Promise<FeatureSettingsView> {
  return call<FeatureSettingsView>("settings_save_api_token", {
    args: { adminToken, api_token },
  });
}

/** 查询管理员密码状态（库里是否已设置、.env 是否还有回退）。 */
export function settingsAdminPasswordStatus(adminToken: number): Promise<AdminPasswordStatus> {
  return call<AdminPasswordStatus>("settings_admin_password_status", {
    args: { adminToken },
  });
}

/** 设置管理员密码：摘要写进数据库，之后登录按库里的摘要校验。 */
export function settingsSetAdminPassword(
  adminToken: number,
  newPassword: Text,
  confirmPassword: Text,
): Promise<AdminPasswordStatus> {
  return call<AdminPasswordStatus>("settings_set_admin_password", {
    args: { adminToken, new_password: newPassword, confirm_password: confirmPassword },
  });
}

/** 清除数据库里的管理员密码，回退到 .env 的 ADMIN_PASSWORD。 */
export function settingsClearAdminPassword(adminToken: number): Promise<AdminPasswordStatus> {
  return call<AdminPasswordStatus>("settings_clear_admin_password", {
    args: { adminToken },
  });
}

/** 可切换的数据库列表（含当前生效标记；不需要管理员权限）。 */
export function dbTargets(): Promise<DbTargetView[]> {
  return call<DbTargetView[]>("db_targets");
}

/** 切换数据库。探测失败时不会真正切换，返回 ok=false 与原因。 */
export function dbSwitch(target: string): Promise<DbSwitchOutcome> {
  return call<DbSwitchOutcome>("db_switch", { args: { target } });
}

/** 打开工单所属产线的「01原始素材」根目录（由 Rust 侧调用系统文件管理器）。 */
export function openOrderRawRoot(department: Text): Promise<Text> {
  return call<Text>("open_order_raw_root", { department });
}

/** 办理页上下文：工单现状 + 该角色专属目录盘点 + 可执行动作。 */
export function processContext(orderId: Text, role: Text, adminToken?: number): Promise<ProcessContext> {
  return call<ProcessContext>("process_context", { args: { orderId, role, adminToken: adminToken ?? null } });
}

export interface ProcessRequest {
  orderId: Text;
  /** 多角色用户本次办理用的身份；服务端会校验它在本机用户的角色列表内。 */
  role: Text;
  /** 管理员会话令牌：持有有效令牌时不受部门范围限制。 */
  adminToken?: number;
  action: Text;
  text?: Text;
  keywords?: Text;
  url?: Text;
  productDir?: Text;
  /** 上传素材的本地来源目录：给出时先把该目录复制进摄影师上传目录；不给则沿用"素材已在 NAS 上传目录"的旧流程。 */
  sourceDir?: Text;
  photographer?: Text;
  reason?: Text;
}

/** 执行一次办理动作（库内流转；文件搬运在文件任务期）。 */
export function processOrder(req: ProcessRequest): Promise<ProcessOutcome> {
  return call<ProcessOutcome>("process_order", { args: req });
}

/** 新建 / 编辑工单的表单（Rust admin_order::OrderForm）。 */
export interface OrderForm {
  id?: Text | null;
  department: Text;
  model: Text;
  name: Text;
  creator: Text;
  requester?: Text;
  project_type?: Text;
  project_content?: Text;
  remarks?: Text;
}

export interface CreateOrderResult {
  order_id: Text;
  remote_error: Text | null;
}

/** 工单表单字典：项目类型 / 项目内容 / 类型-内容级联映射。 */
export interface OrderDictionaries {
  project_types: Text[];
  project_contents: Text[];
  type_contents?: Record<Text, Text[]>;
}

/** 新建 / 编辑工单的下拉选项（只读）。 */
export function orderDictionaries(): Promise<OrderDictionaries> {
  return call<OrderDictionaries>("order_dictionaries");
}

/** 新建工单。管理员传 adminToken 可代任意建单角色（含采购）建单。 */
export function orderCreate(role: Text, form: OrderForm, adminToken?: number): Promise<CreateOrderResult> {
  return call<CreateOrderResult>("order_create", { args: { role, adminToken: adminToken ?? null, ...form } });
}

export interface EditOutcome {
  order_id: Text;
  migrated: Text[];
  skipped: Text[];
  failures: Text[];
  new_product_path: Text | null;
}

/** 编辑工单（仅管理员，含网络盘目录迁移）。 */
export function orderUpdate(adminToken: number, form: OrderForm): Promise<EditOutcome> {
  return call<EditOutcome>("order_update", { args: { adminToken, ...form } });
}

export interface PathEntry {
  label: Text;
  path: Text;
  exists: boolean;
}

export interface DeletePreview {
  order_id: Text;
  paths: PathEntry[];
}

export interface DeleteOutcome {
  order_id: Text;
  deleted: Text[];
  missing: Text[];
  failures: Text[];
  db_deleted: boolean;
}

/** 删除预览：列出全部关联路径与存在状态。 */
export function orderDeletePreview(adminToken: number, orderId: Text): Promise<DeletePreview> {
  return call<DeletePreview>("order_delete_preview", { args: { adminToken, orderId } });
}

/** 删除工单及其网络盘文件（仅管理员，不可恢复）。 */
export function orderDelete(adminToken: number, orderId: Text): Promise<DeleteOutcome> {
  return call<DeleteOutcome>("order_delete", { args: { adminToken, orderId } });
}

export interface PathInspection {
  label: Text;
  path: Text;
  status: Text;
  exists: boolean;
  file_count: number;
  last_modified: Text | null;
  empty_dirs: number;
  garbage: [Text, number][];
  garbage_bytes: number;
  valid_files: number;
  recommend_clean: boolean;
  note: Text;
}

/** 路径检查（仅管理员）。 */
export function orderPathCheck(adminToken: number, orderId: Text): Promise<PathInspection[]> {
  return call<PathInspection[]>("order_path_check", { args: { adminToken, orderId } });
}

/** 删除单个检查路径（仅管理员）。 */
export function orderPathDelete(adminToken: number, orderId: Text, path: Text): Promise<void> {
  return call<void>("order_path_delete", { args: { adminToken, orderId, path } });
}

export interface CleanPreview {
  targeted_dirs: Text[];
  files_to_delete: number;
  bytes_to_free: number;
  drp_kept: number;
}

export interface CleanOutcome {
  deleted: number;
  bytes_freed: number;
  drp_kept: number;
  failures: Text[];
}

/** 清理视频源预览（仅管理员）。 */
export function orderCleanPreview(adminToken: number, orderId: Text): Promise<CleanPreview> {
  return call<CleanPreview>("order_clean_preview", { args: { adminToken, orderId } });
}

/** 清理视频源（仅管理员，删除非 .drp 文件，不可恢复）。 */
export function orderCleanVideo(adminToken: number, orderId: Text): Promise<CleanOutcome> {
  return call<CleanOutcome>("order_clean_video", { args: { adminToken, orderId, confirmId: orderId } });
}

/** 路径权限检查结果（Rust permissions::PermissionResult）。 */
export interface PermissionResult {
  label: Text;
  path: Text;
  need_write: boolean;
  exists: boolean;
  readable: boolean;
  writable: boolean;
  status: Text;
}

export interface PermissionReport {
  share_reachable: boolean;
  targets: number;
  results: PermissionResult[];
}

/** 路径权限检查（仅管理员）：按角色展开基础目录并探测读写。 */
export function pathPermissionCheck(adminToken: number, roles: Text[], departments: Text[]): Promise<PermissionReport> {
  return call<PermissionReport>("path_permission_check", { args: { adminToken, roles, departments } });
}

/** 创建工单反馈（仅管理员）：只推送到外部工单系统。 */
export function orderFeedback(adminToken: number, orderId: Text): Promise<Text> {
  return call<Text>("order_feedback", { args: { adminToken, orderId } });
}

export interface FileTask {
  id: number;
  name: Text;
  state: Text;
  done: number;
  total: number;
  started_at: Text;
  finished_at: Text | null;
  message: Text | null;
}

/** 文件任务列表（任务面板）。 */
export function fileTasks(): Promise<FileTask[]> {
  return call<FileTask[]>("file_tasks");
}

/** 当前是否处于 NAS 只读模式（默认 true）：写素材盘的操作会被后端拒绝。 */
export function nasReadonlyStatus(): Promise<boolean> {
  return call<boolean>("nas_readonly_status");
}

/** 报表：一个计数项。 */
export interface CountItem {
  label: Text;
  count: number;
  percent: number;
}

export interface ReportScope {
  departments: Text[];
  start: Text;
  end: Text;
}

export interface StageDuration {
  stage: Text;
  samples: number;
  avg_hours: number;
  median_hours: number;
  min_hours: number;
  max_hours: number;
}

export interface PersonOutput {
  name: Text;
  role: Text;
  actions: number;
  orders: number;
}

export interface ReportOverview {
  scope: ReportScope;
  totals: {
    total: number;
    by_department: CountItem[];
    by_status: CountItem[];
    by_month: CountItem[];
  };
  stages: StageDuration[];
  people: PersonOutput[];
}

/** 报表中心（只读）。 */
export function reportOverview(scope: ReportScope): Promise<ReportOverview> {
  return call<ReportOverview>("report_overview", { scope });
}

/** 审批用的素材文件。 */
export interface MediaFile {
  rel_path: Text;
  full_path: Text;
  size: number;
  kind: "image" | "video" | "other" | Text;
}

export interface ReviewFiles {
  dirs: Text[];
  files: MediaFile[];
  truncated: boolean;
}

export type PreviewStage =
  | "video"
  | "video_review"
  | "video_post_review"
  | "image"
  | "art_post_review"
  | "photo"
  | "ops"
  | "sales";

/** 列出工单某环节的素材文件（只读）。 */
export function reviewMediaFiles(
  orderId: Text,
  stage: PreviewStage,
  photographer?: Text,
): Promise<ReviewFiles> {
  return call<ReviewFiles>("review_media_files", { args: { orderId, stage, photographer } });
}

export interface PreviewMedia {
  /** 预览流/asset 协议 URL：支持 Range 请求，大文件可直接拖动播放 */
  url: Text;
  mime: Text;
  name: Text;
  size: number;
  /** 若视频编码需转码（如 XAVC 10-bit），返回任务 key */
  transcodeKey?: Text | null;
  /** running / ready / null */
  transcodeState?: Text | null;
  /** 素材盘完整路径 */
  fullPath?: Text;
}

export interface TranscodeStatus {
  state: Text;
  url?: Text;
  name?: Text;
  mime?: Text;
  size?: number;
  error?: Text;
  elapsed?: number;
}

/**
 * 取素材文件的预览地址。只传相对路径，根目录由后端按环节白名单推导，
 * 前端无法借此读取素材盘以外的文件。
 */
export function previewMediaFile(
  orderId: Text,
  stage: PreviewStage,
  relPath: Text,
  photographer?: Text,
  forceTranscode = false,
): Promise<PreviewMedia> {
  return call<PreviewMedia>("preview_media_file", {
    args: { orderId, stage, relPath, photographer, forceTranscode },
  });
}

/** 查询视频转码状态（完成后返回本地 MP4 播放 URL）。 */
export function videoTranscodeStatus(key: Text, name: Text): Promise<TranscodeStatus> {
  return call<TranscodeStatus>("video_transcode_status", { key, name });
}

/** 用系统默认播放器/看图工具打开该素材文件。 */
export function openMediaWithSystem(
  orderId: Text,
  stage: PreviewStage,
  relPath: Text,
  photographer?: Text,
): Promise<Text> {
  return call<Text>("open_media_with_system", {
    args: { orderId, stage, relPath, photographer, forceTranscode: false },
  });
}

/** 已完成模块分类：art = 美工完成，edit = 剪辑完成。 */
export type CompletedKind = "art" | "edit";

export interface CompletedCard {
  id: Text;
  department: Text;
  model: Text;
  name: Text;
  status: Text;
  creator: Text;
  requester: Text;
  updated_at: Text;
  art_progress: Text;
  edit_progress: Text;
  cover_url: string | null;
  cover_name: string | null;
  image_count: number;
  video_count: number;
  has_files: boolean;
}

export interface CompletedGalleryResponse {
  kind: CompletedKind;
  cards: CompletedCard[];
  total: number;
  page: number;
  pageSize: number;
}

export interface CompletedItem {
  name: Text;
  rel_path: Text;
  mime: Text;
  size: number;
  kind: "image" | "video" | "other";
  full_path: Text;
}

/**
 * 「已完成」加载进度事件（后端 Channel 推送，每次调用一条独立通道）。
 * - stage：orders / logs / filter / scan / done，带 message 与已耗时
 * - card：某张卡片扫完 NAS 目录，可以立刻渲染
 */
export type GalleryProgress =
  | { type: "stage"; stage: string; done: number; total: number; message: Text; elapsed_ms: number }
  | { type: "card"; done: number; total: number; card: CompletedCard };

/**
 * 查询美工完成 / 剪辑完成工单卡片列表（部门权限由后端推导）。
 *
 * 传入 `onProgress` 后端会边查边推：数据库阶段每 700ms 报一次心跳，
 * 扫描阶段每扫完一张卡片就推一张，前端可以边收边渲染。
 */
export function completedGallery(
  params: {
    kind: CompletedKind;
    search?: Text;
    department?: Text;
    page?: number;
    pageSize?: number;
    adminToken?: number;
  },
  onProgress?: (event: GalleryProgress) => void,
): Promise<CompletedGalleryResponse> {
  const channel = new Channel<GalleryProgress>();
  if (onProgress) channel.onmessage = onProgress;
  return call<CompletedGalleryResponse>("completed_gallery", { args: params, onProgress: channel });
}

/** 获取某已完成工单的全部成品文件列表（大图弹窗切换用）。 */
export function completedGalleryItems(
  kind: CompletedKind,
  orderId: Text,
  adminToken?: number,
): Promise<{ items: CompletedItem[] }> {
  return call<{ items: CompletedItem[] }>("completed_gallery_items", {
    args: { kind, orderId, adminToken: adminToken ?? null },
  });
}

/** 获取某已完成工单下指定成品文件的预览地址（支持视频转码）。 */
export function completedGalleryFile(params: {
  kind: CompletedKind;
  orderId: Text;
  fileName: Text;
  forceTranscode?: boolean;
  adminToken?: number;
}): Promise<PreviewMedia> {
  return call<PreviewMedia>("completed_gallery_file", { args: params });
}

/** 视频源扫描：一个「源文件」目录。 */
export interface ScanItem {
  department: Text;
  order_folder: Text;
  order_folder_rel: Text;
  path: Text;
  non_drp_count: number;
  drp_count: number;
  size_bytes: number;
  has_raw_backup: boolean;
  raw_photographer: Text;
  raw_backup_path: Text;
  raw_file_count: number;
  raw_status: Text;
}

export interface ScanReport {
  root: Text;
  items: ScanItem[];
  no_backup_count: number;
  total_files: number;
  total_bytes: number;
  skipped: Text[];
}

/**
 * 视频源扫描进度事件（后端 Channel 推送）。
 * - stage：index（建原始素材索引）/ find（找源文件目录）/ check（逐个核对）/ done
 * - item：某个工单目录核对完成，可以立刻渲染这一行
 */
export type ScanProgress =
  | { type: "stage"; stage: string; message: Text; done: number; total: number; elapsed_ms: number }
  | { type: "item"; done: number; total: number; item: ScanItem };

/**
 * 只读扫描 02视频部 源目录（仅管理员）。
 *
 * 传入 `onProgress` 后端会边扫边推：阶段心跳 + 每核对完一个工单推一条，
 * 前端可以边收边渲染表格与统计卡。
 */
export function videoScanSources(
  adminToken: number,
  onProgress?: (event: ScanProgress) => void,
): Promise<ScanReport> {
  const channel = new Channel<ScanProgress>();
  if (onProgress) channel.onmessage = onProgress;
  return call<ScanReport>("video_scan_sources", { args: { adminToken }, onProgress: channel });
}

/** 读上次扫描的落盘缓存；从未扫过返回 null。 */
export function videoScanCached(): Promise<{ scanned_at: Text; report: ScanReport } | null> {
  return call<{ scanned_at: Text; report: ScanReport } | null>("video_scan_cached");
}

/** 「源文件」目录明细里的一个文件。 */
export interface ScanFile {
  name: Text;
  rel: Text;
  size: number;
  is_drp: boolean;
}

/** 单个「源文件」目录的明细（文件清单按占用从大到小，最多 500 个）。 */
export interface ScanDetail {
  path: Text;
  files: ScanFile[];
  files_total: number;
  files_truncated: boolean;
  non_drp_count: number;
  drp_count: number;
  size_bytes: number;
}

/** 读单个「源文件」目录的文件明细（仅管理员，只读；后端会校验路径在扫描根内）。 */
export function videoScanDetail(path: Text, adminToken: number): Promise<ScanDetail> {
  return call<ScanDetail>("video_scan_detail", { args: { path, adminToken } });
}

/** 用系统文件管理器打开目录（kind: "source" 源文件目录 / "backup" 备份目录）。 */
export function videoScanOpenFolder(
  path: Text,
  kind: "source" | "backup",
  adminToken: number,
): Promise<Text> {
  return call<Text>("video_scan_open_folder", { args: { path, kind, adminToken } });
}

/** 导出扫描结果到指定目录（仅管理员）。 */
export function videoScanExport(
  adminToken: number,
  format: "csv" | "txt",
  dir: Text,
): Promise<{ path: Text; rows: number }> {
  return call<{ path: Text; rows: number }>("video_scan_export", {
    args: { adminToken, format, dir },
  });
}

export function versionGate(latest: Text | null): Promise<VersionGate> {
  return call<VersionGate>("version_gate", { latest });
}

/** 用系统默认浏览器打开 http/https 链接；其他协议一律忽略。 */
export async function openExternal(url: Text): Promise<void> {
  if (!/^https?:\/\//i.test(url)) return;
  if (!isTauri) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  await openUrl(url);
}

/** 复制到剪贴板。 */
export async function copyText(text: Text): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** 临时诊断：把一条带前缀的日志写进 Rust 终端输出。 */
export function sendProbe(message: Text): void {
  if (!isTauri) {
    console.log("[PROBE]", message);
    return;
  }
  invoke("client_log", { level: "info", message: `PROBE ${message}` }).catch(() => {});
}

// ---------------------------------------------------------------- 关键配置 / 自动更新

/** 关键配置页初始状态（不需要管理员会话：启动时就要能读）。 */
export function setupStatus(): Promise<SetupStatus> {
  return call<SetupStatus>("setup_status");
}

/** 从内网配置地址拉 `.env` 文本写进本机配置并探测连接；生效需要重启。 */
export function setupFetch(url: Text): Promise<SetupOutcome> {
  return call<SetupOutcome>("setup_fetch", { args: { url } });
}

/** 写入关键配置并探测数据库连接；生效需要重启（`appRestart`）。 */
export function setupSave(args: SetupArgs): Promise<SetupOutcome> {
  return call<SetupOutcome>("setup_save", { args });
}

/** 重启应用让新配置生效（Rust 侧不会返回）。 */
export function appRestart(): Promise<void> {
  return call<void>("app_restart");
}

/** 检查更新：内置镜像优先、官方兜底，全部端点失败才抛错。 */
export function updateCheck(): Promise<UpdateCheck> {
  return call<UpdateCheck>("update_check");
}

/** 下载并安装更新，装完自动重启。进度走 `update://progress` 事件。 */
export function updateInstall(): Promise<void> {
  return call<void>("update_install");
}
