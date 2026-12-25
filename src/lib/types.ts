/**
 * 与 Rust 命令层一一对应的类型定义。
 * 这里的字段名必须与 `src-tauri/src/commands.rs` / `db.rs` 的序列化结果一致。
 */

export interface UserRecord {
  id: number;
  ip: string;
  name: string;
  role: string;
  department: string;
}

export interface BootstrapResponse {
  app_version: string;
  db_connected: boolean;
  db_error: string | null;
  local_ip: string;
  roles: string[];
  departments: string[];
  users: UserRecord[];
  admin_configured: boolean;
  latest_version: string | null;
  /** 当前实际使用的库与主机（由后端按 DB_SWITCH 决定）。 */
  db_name: string;
  db_host: string;
  /** 当前库是否生产库（真数据）。登录页底部标签据此标「生产 / 测试」。 */
  db_prod: boolean;
}

/** 工单行：字段直接平铺（rust 侧 `#[serde(flatten)]`）。 */
export interface WorkOrderRow {
  id: string;
  department: string | null;
  model: string | null;
  name: string | null;
  creator: string | null;
  requester: string | null;
  type: string | null;
  status: string | null;
  art_status: string | null;
  created_at: string | null;
  expected_at?: string | null;
  project_type: string | null;
  project_content: string | null;
  project_type_id: number | null;
  project_content_id: number | null;
  remarks: string | null;
  art_start_time: string | null;
  art_end_time: string | null;
  edit_start_time: string | null;
  edit_end_time: string | null;
  art_progress: string;
  edit_progress: string;
}

export interface OrderLog {
  order_id?: string | null;
  role: string | null;
  user_name: string | null;
  action_type: string | null;
  details: string | null;
  timestamp: string | null;
  ip_address?: string | null;
}

export interface ReviewFeedback {
  file_name: string;
  directory: string;
  reason: string;
  created_at: string;
}

export interface WorkOrderDetail {
  order: Omit<WorkOrderRow, "art_progress" | "edit_progress">;
  logs: OrderLog[];
  art_progress: string;
  edit_progress: string;
  art_finished_steps?: string[];
  edit_finished_steps?: string[];
  feedbacks?: ReviewFeedback[];
}

export interface AdminLoginResult {
  ok: boolean;
  error: string | null;
  /** 成功时由 Rust 签发的管理员会话令牌；管理员命令必须带上。 */
  token?: number | null;
}

/** 日志中心筛选项（字段名与 Rust `LogFilter` 一致：下划线命名）。 */
export interface LogFilter {
  role: string | null;
  user_name: string | null;
  actionType: string | null;
  ip: string | null;
  /** YYYY-MM-DD HH:MM:SS */
  startTime: string | null;
  endTime: string | null;
}

export interface LogPage {
  rows: OrderLog[];
  hasMore: boolean;
}

/** 注意：字段名与 Rust `LogFacets` 的序列化结果一致（下划线命名）。 */
export interface LogFacets {
  roles: string[];
  action_types: string[];
  user_names: string[];
}

export interface LineNotificationView {
  line_name: string;
  notification_type: string;
  dingtalk_webhook: string;
  dingtalk_secret_set: boolean;
  dingtalk_secret_hint: string | null;
  wechat_work_webhook: string;
}

export interface FeatureSettingsView {
  video_review_enabled: boolean;
  video_post_review_enabled: boolean;
  art_post_review_enabled: boolean;
  product_dir_blocked_keywords: string;
  api_token_set: boolean;
  api_token_hint: string | null;
}

export interface SettingsSnapshot {
  roles: string[];
  departments: string[];
  users: UserRecord[];
  notifications?: LineNotificationView[];
  features?: FeatureSettingsView;
}

/** 管理员密码状态（只报是否已设置与生效来源，绝不含密码或摘要）。 */
export interface AdminPasswordStatus {
  /** 库里是否已存密码摘要 */
  stored_in_db: boolean;
  /** `.env` / 环境变量 / 凭据管理器里是否还有 ADMIN_PASSWORD */
  env_configured: boolean;
  /** 两处任一有值 → 可登录 */
  configured: boolean;
  /** 当前生效来源：database / env / none */
  source: "database" | "env" | "none" | string;
}

/** 一个可切换的数据库目标（不含密码）。 */
export interface DbTargetView {
  /** 稳定标识，切换时回传这个值 */
  switch: string;
  name: string;
  user: string;
  label: string;
  /** 是否生产库（真数据）。前端据此在选择时给出显式警告。 */
  prod: boolean;
  /** 该库的密码是否已配置 */
  password_configured: boolean;
  /** 是否为当前生效的库 */
  active: boolean;
}

/** 数据库切换结果。 */
export interface DbSwitchOutcome {
  ok: boolean;
  /** 失败原因（ok=false 时非空）；成功时说明切到了哪个库 */
  message: string;
  db_name: string;
  db_host: string;
}

/** 数据库检查：单项结果。level 决定配色（ok / warn / error）。 */
export interface DbCheckItem {
  group: string;
  name: string;
  level: "ok" | "warn" | "error";
  detail: string;
  /** 非空表示可一键修复，值是 dbFix 接受的 key；业务数据类问题恒为 null。 */
  fix_key: string | null;
}

/** 数据库检查：单表规模。 */
export interface DbTableStat {
  table: string;
  rows: number;
  data_mb: number;
  index_mb: number;
  /** 行均字节数：TEXT 列会把均值拉高 */
  bytes_per_row: number;
}

export interface DbCheckReport {
  db_name: string;
  db_host: string;
  server_version: string;
  charset: string;
  collation: string;
  items: DbCheckItem[];
  tables: DbTableStat[];
  error_count: number;
  warn_count: number;
  ok_count: number;
}

/** 可自动修复的项：只做结构变更（建表 / 加可空列 / 建索引），不动业务数据。 */
export interface DbFixOutcome {
  key: string;
  label: string;
  /** 是否真的执行了；false 表示本来就不需要修 */
  applied: boolean;
  message: string;
}

export interface UserFilter {
  name: string;
  ip: string;
  role: string;
  department: string;
}

export interface VersionGate {
  current: string;
  latest: string | null;
  expired: boolean;
}

/** 当前登录身份（角色选择页产出）。真实身份由 Rust 侧按本机 IP 反查 users 表决定，前端这份仅用于展示。 */
export interface Session {
  userName: string;
  /** 进入后实际生效的角色（「后期审批」会拆回两个审批角色）。 */
  roles: string[];
  /** 该用户拥有的全部角色（不受登录时选择限制），用于办理弹窗里切换身份。 */
  allRoles: string[];
  /** 用于界面展示的角色名（可能是合并后的「后期审批」）。 */
  displayRole: string;
  departments: string[];
  isAdmin: boolean;
  /** 管理员会话令牌（仅管理员身份有），管理台命令必须携带。 */
  adminToken?: number;
}

/** 「视频后期审核」+「美工后期审批」合并后的虚拟角色。 */
export const MERGED_ROLE = "后期审批";

/** 合并角色进入后拆回的原始角色。 */
export const MERGED_ROLE_PARTS = ["视频后期审核", "美工后期审批"];

export const ADMIN_ROLE = "管理员";

/** 创建工单角色（仪表盘「创建新工单」按钮可见角色）。 */
export const CREATE_ORDER_ROLES = ["采购", "运营", "销售"];

/** 办理工单角色（仪表盘「办理」按钮可见角色）。 */
export const PROCESS_ORDER_ROLES = [
  "摄影",
  "美工",
  "剪辑",
  "运营",
  "销售",
  "视频审核",
  "视频后期审核",
  "美工后期审批",
  MERGED_ROLE,
];

/**
 * 管理员可代办的角色：在可办理角色基础上加「采购」。
 * 采购本身不能办理工单，但管理员需要能替采购建单、看采购视角。
 */
export const ADMIN_DELEGATE_ROLES = ["采购", ...PROCESS_ORDER_ROLES] as const;

/**
 * 把用户表里逗号分隔的角色串转成可展示的角色列表：
 * 同时拥有两个审批角色时合并成「后期审批」。
 */
export function displayRoles(roles: string[]): string[] {
  const hasAll = MERGED_ROLE_PARTS.every((r) => roles.includes(r));
  if (!hasAll) return roles;
  const rest = roles.filter((r) => !MERGED_ROLE_PARTS.includes(r));
  return [...rest, MERGED_ROLE];
}

/** 把界面上的展示角色还原成真正生效的角色列表。 */
export function expandRole(displayRole: string, allRoles: string[]): string[] {
  if (displayRole === MERGED_ROLE) return [...MERGED_ROLE_PARTS];
  return allRoles.includes(displayRole) ? [displayRole] : allRoles;
}

/** 素材目录盘点（Rust paths::NodeStock）。 */
export interface NodeStock {
  label: string;
  path: string;
  exists: boolean;
  image_count: number;
  video_count: number;
  other_count: number;
}

/** 办理动作（Rust process::AvailableAction）。 */
export interface AvailableAction {
  key: string;
  label: string;
  enabled: boolean;
  reason: string | null;
  /** 该动作需要文件搬运配合（本期只做库内部分）。 */
  needs_files: boolean;
}

/** 办理页上下文（Rust commands::ProcessContext）。 */
export interface ProcessContext {
  order: {
    id: string;
    department: string;
    model: string;
    name: string;
    status: string;
    art_status: string | null;
    edit_product_path: string | null;
    version: number;
  };
  role: string;
  role_context: Record<string, unknown>;
  actions: AvailableAction[];
  /** 美工流水线状态（与列表页「美工进度」同源推导）。 */
  art_progress: string;
  /** 剪辑流水线状态（与列表页「剪辑进度」同源推导）。 */
  edit_progress: string;
}

/** 一次办理的结果（Rust process::ProcessOutcome）。 */
export interface ProcessOutcome {
  ok: boolean;
  order_id: string;
  new_status: string | null;
  new_art_status: string | null;
  message: string | null;
  trace: { action_type: string; details: string } | null;
  notes: string[];
}

/** 素材计数合计。字段缺失时按 0 计，避免界面出现 undefined。 */
export function stockTotal(stock: NodeStock | undefined | null): number {
  if (!stock) return 0;
  return (stock.image_count ?? 0) + (stock.video_count ?? 0) + (stock.other_count ?? 0);
}

/** 关键配置页：一个可填密码的库（Rust `commands::setup::SetupTargetView`）。 */
export interface SetupTargetView {
  switch: string;
  label: string;
  name: string;
  user: string;
  /** 是否生产库：前端据此给出显式警告。 */
  prod: boolean;
  /** 该库密码对应的 `.env` 键名（`DB1_PASSWORD` / `DB2_PASSWORD`）。 */
  pw_key: string;
  password_configured: boolean;
}

/** 关键配置页初始状态：只回「有没有」，绝不回配置值。 */
export interface SetupStatus {
  /** 当前库没有密码时为 true：启动直接进配置页。 */
  needs_setup: boolean;
  missing: string[];
  env_path: string;
  env_exists: boolean;
  /** 本机配置文件是否已加密（明文 .env 为 false）。 */
  env_encrypted: boolean;
  db_host: string;
  db_port: number;
  db_switch: string;
  admin_password_set: boolean;
  api_token_set: boolean;
  /** 上次用过的配置地址（`WMS_CONFIG_URL`），配置页直接带出来。 */
  config_url: string | null;
  targets: SetupTargetView[];
}

/** 保存关键配置的入参；密码类字段留空表示保持原样。 */
export interface SetupArgs {
  db_host: string;
  db_port: number;
  db_switch: string;
  db1_password?: string;
  db2_password?: string;
  admin_password?: string;
  api_token?: string;
}

/** 保存结果：`ok=false` 时配置已经写进去了，只是数据库连不上。 */
export interface SetupOutcome {
  ok: boolean;
  message: string;
  env_path: string;
  connect_error: string | null;
  /** 本次写进了哪些键（只有键名，没有值）。手动保存时为空。 */
  received: string[];
}

/** 更新检查结果（Rust `commands::update::UpdateCheck`）。 */
export interface UpdateCheck {
  available: boolean;
  current_version: string;
  version: string | null;
  notes: string | null;
  /** 实际命中的更新地址（排查走的是镜像还是官方时用）。 */
  endpoint: string | null;
}

/**
 * 下载进度（`update://progress` 事件载荷）。
 * 测速阶段 stage = "bench"（bench_done / bench_total 递增）；下载阶段 stage = "download"。
 */
export interface UpdateProgress {
  stage: "bench" | "download" | string;
  downloaded: number;
  total: number | null;
  /** 后端滑动窗口算出的速度（字节/秒）。 */
  speed_bps: number;
  /** 当前在用的节点（主机名或提示文案）。 */
  node: string;
  bench_done: number;
  bench_total: number;
}
