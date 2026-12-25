# 素材工单管理系统 · Tauri 2 重构版

[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=white)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.9-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![Rust](https://img.shields.io/badge/Rust-1.90-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Quality gate](https://img.shields.io/badge/npm%20run%20verify-6%2F6-brightgreen.svg)](OPTIMIZATION.md)

原项目是 PySide6 桌面端：[STlxx-lin/asset-tickets](https://github.com/STlxx-lin/asset-tickets)。本仓库是它的
Tauri 2 重构版，**Python 版一行未改**，仍可继续用原仓库维护旧版。

- 技术栈：Tauri 2（Rust）+ React 19 + Vite 7 + Tailwind CSS v4 + [BoardUI](https://github.com/BoardUI/boardui)（React Aria + Tailwind v4 的组件源码分发）
- 数据访问：**全部在 Rust 侧**（sqlx 直连 MySQL、读取本机内网 IP）。浏览器窗口拿不到数据库凭据

已迁移（第一期）：角色选择（内网 IP 识别 / 管理员登录）、仪表盘工单列表与筛选统计、只读工单详情与操作日志。
已迁移（第二期）：**日志中心**（筛选 + 分页）、**系统设置**（角色 / 部门 / 用户管理），均要求管理员会话。
已迁移（第三期）：**办理工单**（9 套角色流程：状态 / 时间 / 美工状态 / 成品路径 + 素材复制与移动 + 操作日志 + 外部系统同步 + 机器人通知）。
已迁移（第四期）：**管理员运维**（新建 / 编辑（含路径迁移）/ 删除工单 / 路径检查 / 清理视频源）。
已迁移（第五期）：**路径权限检查**、**创建工单反馈**、**文件任务面板**（搬运进度实时推送）。
已迁移（第六期）：**报表中心**（工单量分布 / 环节耗时 / 人员产出，全部只读）。

## 一、目录结构

```
├─ src/                     前端（React + TS）
│  ├─ App.tsx               启动装载 → 角色选择 → 工作台
│  ├─ screens/              BootScreen / LoginScreen / DashboardScreen / LogsCenter / SettingsCenter / ComingSoonPage
│  ├─ components/           FilterBar / StatusPill / OrderDetailDrawer / ui-bits
│  ├─ lib/                  api.ts（invoke 封装）/ types.ts / statusMeta.ts / alias.ts / clientLog.ts
│  └─ styles/app.css        BoardUI 主题 + 原版深色色板覆盖 + 状态胶囊样式
├─ components/              BoardUI 组件源码（`npx boardui add <名称>` 安装，可自由修改）
├─ styles/                  BoardUI 主题、字体、全局样式（由 boardui init 生成）
├─ src-tauri/
│  ├─ src/lib.rs            应用入口：插件、启动时连接数据库
│  ├─ src/config.rs         .env 查找顺序、数据库常量、定时安全比较（对齐 src/core/config.py）
│  ├─ src/db.rs             数据库访问（对齐 src/core/database.py；工单/日志只读，系统设置可写）
│  ├─ src/local_ip.rs       本机内网 IP 探测（对齐 database.get_local_ip）
│  ├─ src/progress.rs       美工/剪辑进度推导（逐行移植 main_window.calculate_*_status）
│  ├─ src/commands.rs       Tauri 命令：bootstrap / work_orders / work_order_detail / recent_logs / admin_login / resume_admin / admin_logout / log_facets / log_page / settings_* / db_targets / db_switch / process_context / process_order / client_log / version_gate
│  ├─ src/commands/database.rs  运行期切换数据库（先探测目标库，通过才替换连接池）
│  ├─ src/process.rs        办理流程（9 套角色）：门禁、状态/时间/art_status 写入、文件搬运、日志、通知
│  ├─ src/files.rs          素材搬运：盘点、复制、移动、退回「不通过」（移动绝不覆盖）
│  ├─ src/orders.rs         工单写入层：乐观锁单条 UPDATE、日志（含 order_id 回填）、功能开关
│  ├─ src/paths.rs          素材盘路径模板（对齐 core/paths.py）+ 只读目录盘点
│  ├─ src/remote.rs         外部工单系统同步（白名单主机、禁重定向、超时）
│  ├─ src/notify.rs         钉钉 / 企业微信机器人通知（仅官方域名，失败不阻塞）
│  ├─ capabilities/         窗口权限（只开 core:default、opener、dialog:open）
│  └─ .cargo/config.toml    固定 rustc 1.90（本机 PATH 上的 1.88 会绕过 rustup）
└─ scripts/
   ├─ cargo90.cmd           带 MSVC 环境 + 1.90 cargo 的构建包装脚本
   ├─ clippy90.cmd          带 MSVC 环境 + 1.90 clippy 的检查包装脚本
   ├─ verify.mjs            一键质量门（类型检查 / Biome / 构建 / cargo check / clippy / 测试）
   ├─ ui-verify.mjs         离线 UI 回归总入口：起自带 dev server，跑全部 ui-check-*.mjs
   └─ ui-check-*.mjs        无头浏览器界面走查（桩掉 Tauri 桥，只验证渲染与交互）
```

## 二、开发与构建

前置：

1. Rust **1.90.0**（`rust-toolchain.toml` 已固定；Tauri 2.12 要求 ≥ 1.90）
2. MSVC C++ 生成工具（本机为 `E:\VisualStudio`，包装脚本默认指向 `E:\VisualStudio\VC\Auxiliary\Build\vcvars64.bat`，可用 `VCVARS` 覆盖）
3. Node ≥ 18（本机 24）

```bash
npm install

# 开发（同时启动 Vite 14200 端口与 Tauri 窗口）
# 1420 落在 Windows winnat/Hyper-V 的动态保留区间，会 EACCES；改端口时同步
# vite.config.ts 的 server.port 与 src-tauri/tauri.conf.json 的 build.devUrl
npm run tauri dev

# 只跑 Rust 单测 / 静态检查
scripts\cargo90.cmd test
scripts\clippy90.cmd --all-targets -- -D warnings

# 前端类型检查与打包
npm run typecheck
npm run build

# 生产打包（NSIS 安装包）
npm run tauri build
```

> 直接 `npm run tauri dev` 已可用：`src-tauri/.cargo/config.toml` 把 rustc 指到 1.90，
> 无需再手动处理 PATH 上的 1.88。

### `.env` 放哪里

查找顺序（先命中者胜）：exe 同目录 → macOS `Contents/Resources` → `%APPDATA%\素材工单系统\.env` → 仓库根目录 → 当前工作目录。
环境变量优先于文件，Windows 凭据管理器（`scripts/secrets.ps1`）优先于 `.env`。需要的键见 `.env.example`。

**安装包不再带 `.env`**：里面有生产库密码与管理员密码，不能跟着公开仓库的安装包走。
目标机器第一次启动若缺数据库密码，会直接进「首次配置」页——**只填一个内网配置地址**，
客户端把那边的 `.env` 文本拉回来写进 `%APPDATA%\素材工单系统\.env`，探测能连上就重启生效；
之后可在「系统设置 → 连接配置」里改。配置地址拉不到时，页面上有「手动填写」兜底。

首次连一个新库要先执行 `src-tauri/migrations/` 下的 000–004；`npm run test:db:it` 会自动建临时库并全部跑一遍，
也可以手工 `mysql -u<user> -p <库名> < src-tauri/migrations/002_status_history_and_version_lock.sql`。

### 选哪个库

与 Python 版 `config.DB_SWITCH` 同一套开关，默认 **`db2` = cs1（测试库）**：

| `DB_SWITCH` | 主机 | 库 / 账号 | 密码键 | 用途 |
| --- | --- | --- | --- | --- |
| `db2`（默认） | 192.168.0.54:3306 | `cs1` / `cs1` | `DB2_PASSWORD` | 测试库，随便折腾 |
| `db1` | 192.168.0.54:3306 | `mcs_by_takuya` / `mcs_by_takuya` | `DB1_PASSWORD` | 生产库，真数据 |

切换方式：在 `.env` 写 `DB_SWITCH=db1`（环境变量同名时优先）；也可以在登录页「切换数据库」里临时切，
那次切换只对本次运行生效，重启回到 `.env` 指定的库。启动日志会打印实际连到的库，
形如 `数据库连接成功: cs1@192.168.0.54:3306/cs1`，两个库结构相同、只差数据，排查时以此为准。

切到生产库时登录页会要求先勾选确认，再放开「切换」按钮。

### 自动打包（Windows / macOS）

`.github/workflows/desktop-build.yml` 在两种 runner 上各出一个安装包：

| 平台 | runner | 产物 | 说明 |
| --- | --- | --- | --- |
| Windows x64 | `windows-latest` | `*.exe`（NSIS，当前用户安装） | 平台配置在 `src-tauri/tauri.windows.conf.json` |
| macOS 通用二进制 | `macos-latest` | `*.dmg` | `universal-apple-darwin`，一个包装两种 Mac |

触发方式：

- 推 `v*` 标签（如 `git tag v2.1.0 && git push origin v2.1.0`）→ 打包并在 GitHub 上生成 Release
- 手动跑 `desktop-build`（Actions → Run workflow）→ 只打包，产物在 Actions 页面下载

三个平台都**未签名、未公证**：Windows 首次运行会有 SmartScreen 提示，macOS 需要用户右键打开或在
「系统设置 → 隐私与安全性」里放行。要正式分发需自备证书，再补 `TAURI_SIGNING_*` / Apple 公证凭据。

`keyring` 依赖按平台分别启用后端（Windows `windows-native`、macOS `apple-native`），
详见 `src-tauri/Cargo.toml`；否则在 macOS 上会静默降级成内存 mock，读不到已保存的密钥。

## 三、与 Python 版的对应关系

| 功能 | Python（asset-tickets） | 本版（本仓库） |
| --- | --- | --- |
| `.env` 加载、数据库常量、默认角色 | `core/config.py` | `src-tauri/src/config.rs` |
| 角色/部门/用户、工单、日志查询 | `core/database.py`（SELECT 部分） | `src-tauri/src/db.rs` |
| 本机内网 IP 识别 | `database.get_local_ip()` | `src-tauri/src/local_ip.rs` |
| 美工 / 剪辑进度推导 | `main_window.calculate_art_status` / `calculate_edit_status` | `src-tauri/src/progress.rs`（18 个单测覆盖全部分支） |
| 启动装载 + 进度条 | `ui/splash_screen.py` | `screens/BootScreen.tsx` |
| 角色选择 / 管理员登录 | `ui/character_selection.py` | `screens/LoginScreen.tsx` |
| 仪表盘（三栏、筛选、统计、状态胶囊、右键菜单） | `ui/main_window.py` 仪表盘部分 | `screens/DashboardScreen.tsx` + `components/*` |
| 只读工单详情 | `ui/work_order_detail.py` | `components/OrderDetailDrawer.tsx` |
| 日志时间戳/明细着色 | `work_order_detail.format_log_details` | `OrderDetailDrawer.LogDetails` |
| 日志中心（筛选 + 分页） | `main_window.create_logs_page` + `database.get_logs` | `screens/LogsCenter.tsx` + `commands.rs::log_page` |
| 系统设置-角色/部门/用户 | `main_window.create_settings_page` + `database.add/update/delete_user` | `screens/SettingsCenter.tsx` + `commands.rs::settings_*` |

保留的行为细节（有意对齐，不要随意改）：

- 身份 = 本机 IP 命中 `mcs_by_takuya_users.ip`；同时拥有「视频后期审核」+「美工后期审批」时合并显示「后期审批」
- 管理员密码为空时拒绝一切管理员登录（不做空密码放行）；库内已设密码后以库为准，`.env` 只作回退
- 工单可见范围 = 用户部门；空部门列表直接返回空，不退化成全表查询
- 状态筛选同时匹配 `status` 与 `art_status`；需求人为空显示「没有设置」
- 状态胶囊的百分比与颜色逐项对应原 `StatusProgressDelegate`
- 状态推导依赖日志里的 `工单ID=` 标记，判断顺序与 Python 版一致
- 日志中心：角色/操作类型精确匹配，姓名/IP 模糊匹配，时间为闭区间，每页 300 条（与原版一致）
- 角色/部门/用户保存时，角色与部门仍以逗号串写入（与原表结构一致）

### 管理员会话

`admin_login` 成功后 Rust 签发一次性令牌（只存在 Rust 内存，前端随命令携带），
`resume_admin` 供页面刷新后重新认领，`admin_logout` 作废。所有 `log_*` / `settings_*`
命令在 Rust 侧校验令牌，未授权一律拒绝——绕过界面直接调用命令也改不了数据。

## 四、本期未迁移（仪表盘/详情里的入口均为占位页）

| 入口 | 原因 |
| --- | --- |

| 任务列表（文件传输） | 本期没有任何文件操作 |
| 报表中心 | 原版即为占位页 |

外部工单系统推送（`core/api_manager.py` + `core/status_sync.py`）与钉钉/企业微信通知
（`core/notification.py`）**本期未迁移**：没有任何工单写操作，所以也不会触达外部接口。

## 五、本期写命令只限于系统设置

第二期新增的写操作只有「角色 / 部门 / 用户」三类（管理员专用），工单相关仍是纯读：

```bash
grep -rnE "INSERT|UPDATE|DELETE" src-tauri/src
```

会看到：`get_roles` 的 `INSERT IGNORE`（补默认角色）、`save_user`、`delete_user`、
`add_named`、`remove_named`。**没有任何工单表、日志表的写语句。**

## 五之二、第三期：办理工单的边界

已经可用的部分（与 Python 版行为逐一对照）：

| 流程 | 写入 | 外部同步 | 通知 |
| --- | --- | --- | --- |
| 摄影 / 采购 上传素材 | 日志、`photographer_end_time`(仅外部) | 时间 | 状态变更 |
| 摄影 分发图片 / 视频 | 日志，前期状态推进 `后期待领取` | 状态 | 状态变更 |
| 运营 领取素材 / 添加产品信息 | 日志，`待上架` / `已上架` | 状态 | 无（同原版） |
| 销售 领取素材 | 仅日志 | 无 | 无（同原版） |
| 美工 领取素材 / 选成品 / 分发 | `art_start_time`、`art_end_time`、`edit_product_path`、`art_status` | 时间（art 时间是本地+外部字段） | 审批提请 / 状态变更 |
| 剪辑 领取素材 / 选成品 / 提交审核 / 分发 | `edit_start_time`、`edit_end_time`、`edit_product_path`、`status` | 时间 + 状态 | 审核提请 / 状态变更 |
| 视频审核 通过 / 退回重拍 | `status` | 状态 | 状态变更 |
| 视频后期审核 通过 / 退回重剪 | `status` | 状态 | 通过 / 退回通知 |
| 美工后期审批 单侧通过 / 退回 | `art_status`（两侧都完成后 `美工已完成`） | 无（本地字段） | 审批通过 / 退回通知 |

**文件搬运（`src/files.rs`）**：第三期后续已补齐，与 Python `task_manager.Task.run` 语义对齐：

| 动作 | 文件操作 | 源目录 |
| --- | --- | --- |
| 摄影分发图片 / 视频 | 复制（只搬对应类型） | 摄影师上传目录 → 美工待领取 |
| 剪辑提交后期审核 | 复制（排除 `源文件`/`不通过`） | 成品目录 → 视频待审核中转 |
| 剪辑分发运营 / 销售 | 复制（同上） | 成品目录 → 素材中心 |
| 美工分发运营 / 销售 | 复制（排除 `源文件`；成品目录为空时拒绝分发） | 成品目录 → 待审批或素材中心 |
| 运营 / 销售领取素材 | 移动到所选存放目录下的 `工单ID 型号 名称` | 素材中心 |
| 美工 / 剪辑领取素材 | 移动（只搬图片 / 只搬视频） | 待领取 → 00待处理 |
| 美工 / 剪辑选成品路径 | 把作品移出素材盘到所选目录 | 00待处理 |
| 美工后期审批通过 | 移动单侧成品 | 待审批/01运营或02销售 → 素材中心 |
| 三个退回动作 | 移动到同级 `不通过/`（重名自动加序号） | 被退回文件 |

安全规则：

- **移动绝不覆盖**：目标同名且大小不同时保留源文件并报错；同名且大小相同视为重复项跳过
- **不跟随符号链接**；相对路径经规范化校验，`..` 与绝对路径一律拒绝
- **只删空目录**：移动成功后清理源目录的空子目录，不删除任何仍有内容的目录
- 文件搬不动时**整条动作中止**，状态与日志都不写；若文件已搬走但写库失败，错误信息会明确告知新位置

安全与一致性：

- 全部写入走 `src/orders.rs` 的乐观锁（`version` 条件更新）；冲突时提示"已被其他客户端修改，请刷新"并拒绝覆盖
- 状态/时间写入后同步外部系统，**失败即回滚本地**（时间回 NULL、状态回旧值），与 `status_sync.py` 一致
- 外部 API 只允许 `http/https://192.168.0.54` 且不跟随重定向；机器人 webhook 只允许钉钉/企微官方域名
- 角色与动作在 Rust 侧双向校验：角色必须属于 9 个已知角色，动作必须属于该角色且在白名单内
- 目录盘点只读：`std::fs::read_dir` 递归计数，不打开、不修改任何文件

## 五之三、第四期：管理员运维

| 功能 | 行为 | 不可逆点 |
| --- | --- | --- |
| 新建工单（采购/运营/销售） | 写库（初始状态「拍摄中」）+ 推送到外部工单系统 + 日志 | 外部同步失败只提示，不回滚本地（与原版一致） |
| 编辑工单（管理员） | 产线/型号/名称变化时先迁移网络盘目录，再写库 | 目标已存在→跳过不覆盖；任一迁移失败→**回滚已迁移项并中止**，不写库 |
| 删除工单（管理员） | 列出 24 项模板路径 + 自定义成品路径 → 逐条删除 → 删库 | **递归删除目录**；任一路径失败即中止、工单记录保留；需输入工单 ID 二次确认 |
| 路径检查（管理员） | 24 项逐目录统计：文件数、最后修改、空目录、垃圾文件、"推荐清理" | 面板内的单行「删除」同样不可恢复，只允许删除本工单的模板路径 |
| 清理视频源（管理员） | 两个 `源文件` 目录下删除**非 .drp** 文件，再清空子目录，保留 .drp | **不可恢复**；先弹预览（文件数/体积/保留 .drp 数），确认后才执行 |

安全细节：

- 新建工单的角色在 Rust 侧再次校验（只允许采购/运营/销售），型号/名称拒绝 `#%&*|\:"<>?/` 等字符（与 Python 版 `INVALID_PATH_NAME_CHARS` 一致）
- 清理视频源要求提交的 `confirmId` 与目标工单一致，防止前端拿错工单
- 删除单条路径前会比对：路径必须属于本工单的 24 项模板之一，否则拒绝
- 所有管理员命令都要求管理员会话令牌；所有成功操作都写操作日志

## 五之四、BoardUI 组件使用情况

所有弹层统一使用 BoardUI 组件，不再自绘遮罩：

| 场景 | 组件 |
| --- | --- |
| 管理员登录 | `Modal` + `ModalHeader/Body/Footer`，表单化（Enter 提交） |
| 办理工单 | `Modal`（xl）+ `Select` / `Input` / `Textarea` |
| 新建 / 编辑工单 | `Modal`（lg）+ `Select` / `Input` / `Textarea` |
| 路径检查 | `Modal`（xl）+ `Tabs`（正常/已领取 · 不存在 · 建议清理）+ `Button` |
| 删除工单 / 清理视频源 | `Modal` + `AlertDialog` 二次确认（danger 变体） |
| 用户编辑 | `Modal`（lg） |

交互由 React Aria 提供：焦点锁定在弹层内、Esc 关闭、背景禁止滚动、关闭后焦点回到触发按钮。
表格、右键菜单、状态胶囊仍为项目自绘（需要与 Python 版列宽/配色逐项对齐）。

## 五之五、第五期：权限检查 / 工单反馈 / 任务面板

| 功能 | 行为 | 说明 |
| --- | --- | --- |
| 路径权限检查（管理员） | 按角色展开网络盘**基础目录**（9 个角色 × 产线），逐项探测读/写 | 写权限用「建临时文件再删」判定；每项 2 秒超时，超时按「无权限」；`\dabadoc` 根无共享名，改用 4 个真实子共享探测 |
| 创建工单反馈（管理员） | 只推送到外部工单系统的 create 接口，不回写本地库（与原版同语义） | 成功后写一条「创建工单反馈」日志；失败直接报错，不改本地数据 |
| 文件任务面板 | 每次素材搬运登记为一个任务：进行中 → 进度 → 已完成/失败 | 通过 `wms://file-task` 事件实时推送；搬运失败时任务标记「失败」并附前两条错误 |

任务面板的设计取舍：**办理仍是同步的**（文件搬完、状态写入后才返回），任务面板只增加过程可见性，
不改变事务顺序，因此不会出现「任务显示完成但状态没写」的错位。

事件通道实现细节：全局静态里**不持有 `AppHandle`**（实测会让测试二进制在启动时
`STATUS_ENTRYPOINT_NOT_FOUND` 崩溃），改为启动时注入一个闭包作为发送器。

## 五之六、NAS 读写模式（默认可写）

默认**放开写操作**；需要只读时设置环境变量 `WMS_NAS_READONLY=1` 后重启即可。

| 层 | 做法 |
| --- | --- |
| 策略开关 | `src-tauri/src/nas_policy.rs`，默认 `READ_ONLY = false`（可写）；`WMS_NAS_READONLY=1/true/yes` 切只读 |
| 命令闸门 | 编辑工单（可能迁移目录）、删除工单、删除路径、清理视频源、以及所有搬运类办理动作，执行前调用 `ensure_writable`，只读模式下直接返回拒绝原因 |
| 盘根预检 | 删除工单 / 编辑工单（迁移）/ 删除路径 / 清理视频源在碰盘前调用 `permissions::require_volumes`：网络共享整体不可达时直接拒绝，避免「库已删、盘还在」或「库已改名、目录没搬」 |
| 权限检查 | 改为**纯读取**：只列目录判断可读；不再创建临时探测文件（早期实现会写入后删除，已废弃） |
| 前端 | 启动时查询 `nas_readonly_status`；顶部显示「NAS 只读模式」提示条，编辑/删除/清理/搬运按钮置灰并给出原因 |

仍可正常使用（不写素材盘）：仪表盘查询、工单详情、日志中心、系统设置、新建工单（只写数据库与外部系统）、
路径检查（只读扫描）、路径权限检查（只读探测）、创建工单反馈、任务面板、运营「添加产品信息并上架」、
视频审核/后期审核「通过」（只改状态与日志）。

如确需只读：设置环境变量 `WMS_NAS_READONLY=1` 后重启。启动日志会打印只读提示。

## 五之七、第六期：报表中心

原 PySide6 版的报表中心只是占位页，本版按确认过的三个口径实现，**全部只读**：

| 维度 | 口径 |
| --- | --- |
| 工单量与状态分布 | 按产线 / 状态 / 月份计数，带占比；空状态归为「未设置」，月份按时间正序 |
| 环节耗时 | 取每个工单每个环节的**首次**到达时间，减去工单创建时间（小时）；给出样本数、平均、中位、最快、最慢，按平均耗时倒序，第一条标「瓶颈」 |
| 人员产出 | 只统计完成/推进类动作（16 种），不计驳回与查看；按人汇总动作次数与涉及的不同工单数 |

权限：查询范围限定为当前登录用户可见的产线；部门列表为空时直接返回空报表（与仪表盘同一口径）。
SQL 只有 SELECT，不写库、不访问素材盘，因此在 NAS 只读模式下照常可用。

## 六、安全与运维（v2.0 起）

### 6.1 身份认证（服务端推导，不信前端）

普通用户的身份**唯一来源**是本机内网 IP 命中 `mcs_by_takuya_users.ip` 的那一行：
Rust 侧 `AppState::resolve_actor` / `resolve_departments` 在每条业务命令里重新反查，
前端传的 `role` 只当作「多角色用户本次想用哪个身份」，且必须在该用户角色列表内。

- 影响的命令：`process_context`、`process_order`、`order_create`、`work_orders`
- 本机 IP 未登记 → 直接报错「本机 IP 未在通讯录登记」
- `work_orders` 的部门列表由服务端推导，前端传什么都会被忽略

### 6.2 密钥读取顺序

`.env` 不再是唯一来源，读取优先级：

1. 环境变量
2. **Windows 凭据管理器**（target `wms/<KEY>`，DPAPI 加密）
3. `.env` 文件

```powershell
# 写入（交互式输入，不进命令历史）
.\scripts\secrets.ps1 set DB2_PASSWORD
.\scripts\secrets.ps1 set ADMIN_PASSWORD
.\scripts\secrets.ps1 set API_TOKEN
```
写入后可从 `.env` 删除对应行。

> `ADMIN_PASSWORD` 只是引导 / 应急回退：一旦在「系统设置 → 安全设置」里设置过密码，
> 登录就以库内摘要为准（见 6.16），`.env` 的这项不再影响登录。

### 6.3 .env 查找顺序

1. exe 同目录
2. macOS `Contents/Resources`
3. `%APPDATA%\素材工单系统\.env`（per-user 安装后 exe 目录写不进去时的落点）
4. 开发期仓库根 `.env`
5. 当前工作目录

### 6.4 审计日志

敏感操作写入独立表 `mcs_by_takuya_audit`（不混在工单日志里）：
`admin_login_ok` / `admin_login_fail` / `settings_add_named` / `settings_remove_named` /
`settings_save_user` / `settings_delete_user` / `order_delete` / `order_clean_video`。

建表：`mysql -u<user> -p <库名> < ..\migrations\001_audit_log.sql`
表不存在时应用只记 warn 不报错，可后补。

### 6.5 管理员登录防护

连续失败按 2ⁿ 秒退避（上限 5 分钟），成功后清零。`resume_admin` 只在无会话时认领令牌，
不会顶掉现任管理员。

### 6.6 日志落盘

stdout + `%LOCALAPPDATA%\takuya.material.workorder.system\logs\wms.log`（5 MB 滚动，保留 5 份）。
打包后的 GUI 程序也能排查问题。

> 注意：tauri-plugin-log 的 `LogDir` 取的是 identifier 对应的**本地**应用数据目录
> （`tauri.conf.json` 的 `identifier` = `takuya.material.workorder.system`），不是 `%APPDATA%`。

### 6.7 版本闸门

Tauri 版走**独立版本线 v2.x**（高于 Python 老版 v1.x），避免共用版本表时被误判过期。
发布新版时同步升级三处：`src-tauri/src/config.rs::APP_VERSION`、`package.json`、`src-tauri/tauri.conf.json`。

### 6.8 发布构建

```powershell
.\scripts\build_release.ps1
```
依次执行：`.env` 打包泄露检查 → `npm ci` → typecheck → vite build → `cargo test` → `clippy -D warnings` → `tauri build`。

### 6.9 NAS 可写模式警示

默认写盘模式下，仪表盘**常驻红色横幅**提示「会对素材盘执行创建、移动与删除操作」；设置 `WMS_NAS_READONLY=1` 后恢复只读提示条。

### 6.10 数据库检查与修复（v2.1 起）

「系统设置」右侧新增「数据库检查」页（仅管理员）。全部只读，不做写操作。

检查分组：

| 分组 | 内容 |
| --- | --- |
| 表结构 | 6 张必需表是否齐全 |
| 迁移 | 审计表（001）、`edit_product_path` 列（004）是否到位 |
| 管理员密码 | 设置表是否就绪、库内密码摘要是否已设置且格式可用（只报状态，绝不回显摘要） |
| 索引 | `idx_logs_order_time` / `idx_logs_action_time` 是否存在 |
| 数据一致性 | 用户 IP 重复、用户无角色、工单产线断链 |
| 容量 | 各表行数 / 数据 / 索引 / 行均字节，超 500 万行给归档提醒 |

**修复按钮**只覆盖结构类问题，且都可重复执行（幂等）：

| 修复项 | 动作 | 是否动数据 |
| --- | --- | --- |
| 缺审计表 | `CREATE TABLE IF NOT EXISTS` | 否 |
| 缺 `edit_product_path` 列 | `ADD COLUMN ... DEFAULT NULL` | 否（已有行填 NULL） |
| 缺日志索引 ×2 | `ADD INDEX` | 否 |
| 缺设置表 | `CREATE TABLE IF NOT EXISTS app_system_settings` | 否 |

**故意不提供自动修复**的项（自动改会篡改人事/业务数据，必须人工判断）：
用户 IP 重复、用户无角色、工单产线断链、必需表整体缺失。

安全措施：

- 修复项是白名单（4 个固定 key），其他输入一律拒绝
- 需管理员会话令牌
- DDL 全部为代码内常量；唯一的动态部分是日志表时间列名，它取自 `information_schema`
- 每次修复写 `db_fix` 审计记录
- 前端执行前二次确认，写明「不会修改已有数据」

每次登录管理员的成功/失败都会写入 `mcs_by_takuya_audit`（含 IP 与时间），可用于发现暴力尝试。

### 6.11 部门与角色隔离（v2.0 起）

| 层 | 规则 |
| --- | --- |
| 身份来源 | 本机内网 IP 反查 `mcs_by_takuya_users`；前端自报的 role/user_name/ip 一律忽略 |
| 工单可见范围 | 普通用户只能看到 `工单.department ∈ 本人部门`；管理员看全部 |
| 办理范围 | `process_context` / `process_order` 均校验部门归属，越界直接拒绝 |
| 角色下拉 | 普通用户只列本人拥有的办理角色；管理员可切全部角色 |

### 6.12 长列表性能

工单表格采用窗口化渲染（`src/lib/useVirtualRows.ts`）：只渲染可视区 + 前后各 8 行，其余用等高占位撑开滚动条。

| 指标 | 改造前 | 改造后 |
| --- | --- | --- |
| 971 行时 DOM 节点 | 18,666 | 945 |
| 3000 行时 DOM 节点 | 约 57,000 | 945（与数据量无关） |

回归闸门：`npm run perf:guard`（DOM 节点 ≤ 3000、渲染行 ≤ 120，超阈值退出码 1）。

后端同时收窄了日志查询：进度推导只取 6 类相关动作（返回行数 -68%），并按 400 个 ID 分块，避免绑定参数过多。

### 6.13 发布前检查清单

1. `cargo test --all-targets`（465 项）与 `cargo clippy --all-targets -- -D clippy::pedantic` 全绿
2. `npm run typecheck` / `npm run build` 通过
3. `npm run perf:guard` 通过（需先起 `npm run dev`）
4. 关键 UI 回归通过：`npm run test:ui`（自带离线 dev server，不连库、不碰素材盘；也可 `npm run verify --with-ui` 与其它门禁一起跑）
5. `WMS_DB_IT=1 cargo test --test db_check_it` 真库检查通过
6. 安装包**不含** `.env`（`bundle.resources` 已移除该项）：目标机器首次启动走「首次配置」页
7. 目标库已执行 `migrations/001`（审计表），或进「数据库检查」页点「修复」

当前版本 **v2.2.0**（摄影「上传素材」支持选择本地来源目录，复制进摄影师上传目录后再推进状态）。

### 6.14 近期功能对齐优化

- **系统设置扩展（`SettingsCenter`）**：新增「通知配置」Tab（按产线配置钉钉 / 企业微信 Webhook、强制 HTTPS 官方域名、加签 Secret 脱敏保持与显式清空、一键发送测试通知）与「功能设置」Tab（3 项工作流审核开关、后期成品目录禁用关键字、外部系统 API Token 脱敏更新）。
- **工单详情强化（`OrderDetailDrawer`）**：展示退回修改意见红卡（优先读取 `mcs_by_takuya_review_feedback`，退回/审批/重传自动同步写入与清理，并支持从退回日志兜底提取原因）、6 步美工/剪辑进度节点高亮、「期望完成」字段、「打开素材根目录」以及直达「办理此工单」按钮。
- **工作台交互与编辑器**：表格全列点击排序（升序 / 降序 / 默认）、右侧工单统计行点击切换状态筛选、左侧实时操作记录提取工单号点击跳转详情、60s 自动静默刷新开关（默认关闭，持久化于 `localStorage`），以及新建/编辑工单弹窗支持「项目类型 → 项目内容」级联筛选。
- **安全设置页**：新增「安全设置」Tab，可在线设置 / 清除管理员密码（见 6.16），数据库检查页同步补上「管理员密码」一组检查项。

### 6.15 运行期切换数据库（v2.1 起）

登录页底部除「库名@主机」外还标一枚「测试库 / 生产库」徽标（生产库为警示红），旁边是「切换数据库」。
`DB_SWITCH` 仍是启动时的默认库，弹窗只改**本次运行**用哪个库：

| 环节 | 行为 |
| --- | --- |
| 列可选库 | `db_targets` 返回 `DB_TARGETS` 两项（`cs1` 测试库在前、`mcs_by_takuya` 生产库在后），带 `prod` / `password_configured` / `active` |
| 先探测再切 | `db_switch` 先连目标库、查 6 张必需表；**探测不过就保持原库不动**并返回原因（不会把应用切成一个用不了的库） |
| 切换动作 | 探测通过才建正式连接池，整体替换 `AppState` 里的配置与池；老池子在最后一批查询结束后自行释放，进行中的请求不被打断 |
| 生产库确认 | 目标 `prod=true` 且不是当前库时，前端要求先勾「我确认要操作生产库数据」才放开「切换」按钮 |
| 会话作废 | 切换成功后清掉管理员令牌（旧库里的密码摘要不该继续生效），页面 600ms 后自动重载，用新库重新解析本机身份 |
| 不写 `.env` | 切换只在运行期生效，重启回到 `.env`/`DB_SWITCH` 指定的库——「切错了重启就恢复」是可靠的兜底 |

### 6.16 管理员密码存数据库（v2.1 起）

改密码不再需要停机改 `.env`：「系统设置 → 安全设置」可在线设置 / 清除管理员密码。

| 项 | 说明 |
| --- | --- |
| 存储 | `app_system_settings.admin_password_hash`，值是 `pbkdf2_sha256$<迭代次数>$<salt_hex>$<hash_hex>`（PBKDF2-HMAC-SHA256，210k 次），**不存明文** |
| 校验顺序 | 库里有摘要就用库里的；没有才回退到 `.env` / 环境变量 / Windows 凭据管理器的 `ADMIN_PASSWORD` |
| 两处都空 | 拒绝一切管理员登录（与改造前一致，不放松） |
| 换算法 | 摘要自带算法与迭代次数，后续换算法可平滑迁移，不用改数据 |
| 审计 | `settings_set_admin_password` / `settings_clear_admin_password` 只记动作，不记密码、不记摘要 |
| 密码强度 | 至少 6 位，两次输入需一致；清除后若 `.env` 也没有密码，将无人能登录管理员 |

数据库检查页（6.10）会顺带报「设置表是否存在 / 库内密码是否已设置 / 摘要格式是否可识别」，
格式坏了会明确提示「管理员登录会一直失败，请重设密码」，而不是让人对着登录框猜。

### 6.17 后端并发与查询收窄（v2.1 起）

| 位置 | 改动 |
| --- | --- |
| `bootstrap` | 用户 / 角色 / 部门 / 最新版本 / 管理员密码摘要 5 个独立查询改成 `tokio::join!` 并发，把 4 个 RTT 压成 1 个 |
| `work_order_detail` | 工单主行 + 时间线并发；审核反馈表查询失败只降级为空（老库没这张表也能打开详情） |
| 进度日志查询 | 仍按 400 个工单 ID 分块，块间并发；只取 7 类进度相关动作 |
| `get_user_by_ip` | 本机身份反查走 `TRIM(ip) = ?` 精确查询，不再把整张用户表拉回来线性扫 |
| 详情主行 | `expected_at` 列直接按「有列」查询，只在 `Unknown column` 时降级重试，省掉每次的 `information_schema` 探测 |
| 连接池 | `min_connections(2)` 保持温手，`max_connections(10)` 给上面的并发查询留余量 |

## 七、已知限制

- 第四期的**删除 / 清理 / 路径迁移都只在临时目录单测与桩环境验证**，没有对真实素材盘执行过删除；
  首次上线建议先拿一张废弃测试工单走完"新建 → 编辑（改名触发迁移）→ 路径检查 → 清理视频源 → 删除"全流程
- 办理工单的**写入与文件搬运链路只在单元测试与桩环境验证过**：文件层有 8 个临时目录单测
  （复制/移动/不覆盖/拒绝 `..`/退回不覆盖），但真实素材盘 `\dabadoc` 上的搬运未实跑；
  建议先在测试库与测试目录走一遍 9 套流程再上生产
- 系统设置的角色/部门/用户增删改**在开发库外尚未实跑**：写入会直接改生产表，只在单测与桩环境验证过接口契约。
  上生产前建议先在测试库跑一遍。
- 离线/并发/规模的验收仍跑在临时盘根与临时库上：离线模拟的是「操作开始前盘根不存在」而非中途断连；
  并发是同一进程两个线程、不是两台电脑；规模是 2000 文件 / 30 层深路径，不是真实单目录上万文件。
  真实 `\\dabadoc` 上的删除 / 迁移仍未执行；首次上线仍建议先拿废弃测试工单走完整流程。
- 开发期 `cargo` 需 1.90：`src-tauri/.cargo/config.toml` 已固定，另有 `scripts/cargo90.cmd`、`scripts/clippy90.cmd`。
- 日志中心与设置页依赖管理员会话；刷新页面会回到登录页（会话令牌在 Rust 内存中保留，可用 `resume_admin` 认领）。

## 八、回滚

本仓库只包含 Tauri 端，不涉及 Python 版代码；需要旧版时直接使用
[STlxx-lin/asset-tickets](https://github.com/STlxx-lin/asset-tickets)。

## 九、验证与质量门

全部检查收敛成几条 npm script，任何一步非零即整体失败：

| 命令 | 覆盖 | 需要 |
| --- | --- | --- |
| `npm run verify` | 类型检查 / Biome / 构建 / cargo check / clippy pedantic / 全量测试（6 项） | 无 |
| `npm run verify:fast` | 跳过构建与测试，只跑静态检查（4 项） | 无 |
| `npm run verify:full` | 再追加临时 MariaDB 集成测试与验收工单 | 首次联网下载 ~90 MB |
| `npm run verify:ui` | 再追加关键 UI 回归（自带离线 dev server） | msedge |
| `npm run test:ui` | 只跑 8 个 UI 脚本 | msedge |

当前基线：Rust **465 passed / 0 failed**（11 个二进制）、clippy pedantic **0**、UI 回归 **8/8**。
细节与踩坑记录见 [OPTIMIZATION.md](OPTIMIZATION.md)。

## 十、自动更新与首次配置

更新源是 GitHub Release（仓库已公开）。客户端按顺序试三个端点，先返回有效 release 的胜出：

1. `https://gh-proxy.com/` + `releases/latest/download/latest.cn.json`（镜像下 manifest，镜像下安装包）
2. `releases/latest/download/latest.cn.json`（官方下 manifest，镜像下安装包）
3. `releases/latest/download/latest.json`（全走 GitHub 官方）

可用 `.env` / 环境变量的 `WMS_UPDATE_ENDPOINTS`（逗号分隔）整体覆盖，镜像换域名不用重新打包。

- **验签**：安装包用 `tauri.conf.json` → `plugins.updater.pubkey` 验签，镜像只能加速、不能篡改。
- **签名私钥**：`TAURI_SIGNING_PRIVATE_KEY`（仓库 Actions Secrets）。丢了就再也发不了更新，务必离线备份。
- **发布**：推 `v*` 标签 → CI 打包签名 → 生成 `latest.json` 与 `latest.cn.json` → 上传 Release。
  `latest.cn.json` 由 `scripts/make-update-manifest.mjs` 生成（安装包地址带镜像前缀）；缺 `.sig` 直接失败。
- **检查更新**：启动时查一次，**应用开着也每 30 分钟自动复查一次**（窗口最小化/不可见时不查，
  切回前台且距上次检查已满 30 分钟会立刻补查）；有新版本才弹窗，「稍后」只对当前版本生效，
  之后发了更新的版本会再弹。也可在「系统设置 → 软件更新」手动查，设置页会显示实际命中的端点。
- **下载加速（自动测速 + 多节点并发 + 断点换源续传）**：
  - manifest 请求带 `?cb=<毫秒>` 破缓存：代理会缓存 `releases/latest/...` 导致读到上一个版本，加参数后总能拿到最新。
  - 内置节点：`gh-proxy.com`、`edgeone.gh-proxy.com`、`hk.gh-proxy.com`、`gh-proxy.org`，外加官方直连；
    下载前每个节点拉 256 KB 小样测速（5 秒封顶，24 KB 下限），按实测速度排序，节点列表可用 `WMS_UPDATE_MIRRORS` 覆盖。
  - 支持分段（Range）的节点参与多源并行（缺省 8 路，`WMS_UPDATE_PARALLEL` 可调），分段撒到不同节点；
    每段核对服务端 `Content-Range` 起始字节是否与断点一致（对不上直接拒收换节点，防止拼接错位），
    卡住 15 秒或断开就从断点换下一个节点续传。验签与安装仍由插件完成。
  - 测速阶段界面就显示「正在测速加速节点 x/y」，下载阶段显示百分比、已下/总大小、速度与当前节点名。
- **内网分发用内置密钥加密（所有设备可解）**：配置地址可以返回 `WMSENC2:` 开头的加密文件
  （AES-256-GCM，nonce 12 字节 + 密文 + tag，base64），密钥固定写在 `src-tauri/src/secret.rs` 的
  `SHARED_KEY_HEX`，**所有设备拉到即自动解密，零操作**。用 `node scripts/encrypt-env-shared.mjs
  --source .env --dest .env.shared` 生成，脚本密钥必须与 Rust 常量一致。
  安全边界：密钥随仓库与安装包公开，只防抓包/日志/缓存/误传这类被动泄密，拿到安装包的人能解出来；
  要更强需改口令派生密钥。本机落盘仍再套一层 DPAPI（见下条）。
- **本机配置加密落盘**：配置页写进本机的 `.env` 用 Windows DPAPI 加密（`WMSENC1:` + base64 密文，
  密钥由系统按「当前用户 + 本机」派生，不落盘），读取时自动解密；手工放的明文 `.env` 照常可读。
  换用户或换机器解不开——那台机器会回到「首次配置」页重新填。加密文件不能手工编辑，改配置走「连接配置」页。
- **首次配置**：安装包不带密钥，缺数据库密码时启动进配置页，**只填一个内网配置地址**：
  - 地址返回 `.env` 文本（`KEY=VALUE`，可带 `#` 注释）——把现成的 `.env` 挂到内网 web 上即可，不用另维护格式。
  - 只认 `DB_HOST` / `DB_PORT` / `DB_SWITCH` / `DB1_PASSWORD` / `DB2_PASSWORD` / `ADMIN_PASSWORD` / `API_TOKEN`，
    其余键一律忽略（远端不能往本机配置里塞任意内容）；`DB_SWITCH` 与 `DB_PORT` 写进去前会校验。
  - 写进 `%APPDATA%\素材工单系统\.env` 并记住地址（`WMS_CONFIG_URL`），探测能连上就重启；拉不到时可手动填写。
  - 传输是**内网明文 http**：同一局域网内被抓包就能看到数据库密码，只在公司内网用；要更严就走 https。
- **ffmpeg**：`scripts/fetch-ffmpeg.mjs` 构建期下载（`FFMPEG_URL` 可指到内网镜像，`FFMPEG_SHA256` 可校验）；
  只有 Windows 打包需要，macOS 走系统 ffmpeg。
