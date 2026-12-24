# 桌面端优化报告（desktop/）

> 记录时间：2026-11-13（T9 追加于 2026-11-14 01:30，T11/T12 追加于 2026-11-14 02:20–03:10，T13/T14 追加于 2026-11-14 03:20–04:55，T15 追加于 2026-11-14 05:05，T17 追加于 2026-11-14 19:25–20:05，T18 追加于 2026-11-15 01:50–02:30，T19 追加于 2026-11-15 02:30–03:05，T20 追加于 2026-11-15 03:18–03:45，T21 追加于 2026-11-15 17:44–18:10，T22 追加于 2026-11-15 18:20–18:45，T23 追加于 2026-11-15 19:00–19:35，T24 追加于 2026-11-15 22:40–23:10，T25 追加于 2026-11-15 23:12–23:40，T26 追加于 2026-11-16 07:50–08:05，T27 追加于 2026-11-16 08:20–08:35，T28 追加于 2026-11-16 09:00–09:30，T29 追加于 2026-11-16 09:40–10:05）· 范围：`desktop/`（Tauri 2 + React 19 + BoardUI 0.5.9）
> 本轮主体是「不改功能、只修质量与性能」的技术债清理；呈现层由 T27/T28 把美工 / 剪辑两条流水线分开显示，并在 T29 修正了剪辑状态与审核门禁互相矛盾的旧口径，共 5 项改动 + 19 轮追加治理（T9 阻塞 IO、T11 工程化补齐、T12 Biome 清零、T13 god module 拆分、T14 质量门固化与真库集成测试、T15 CI 定义、T17 两个次级 god module 再拆、T18 `process.rs` 与 `check_database` 再拆、T19 `commands.rs` 与 `files.rs` 再拆、T20 `commands/maintenance.rs` 与 `process/review.rs` 再拆、T21 三处超长函数抽私有 fn、T22 补 23 个白盒单测、T23 素材盘根可配置与验收工单真跑、T24 盘根离线预检与并发删除幂等、T25 前端 UI 回归基线、T26 关键 UI 回归自动化、T27 详情分开美工/剪辑状态、T28 办理弹窗识别两条流水线、T29 剪辑状态与审核门禁对齐），全程未触碰 Python 旧应用（`src/`、`main.py`、`requirements.txt` mtime 未变），未连生产库，未对真实素材盘 `\\dabadoc` 执行任何写操作（T23 首次把删除/迁移/清理整条破坏性链路端到端真跑了一遍，T24 又补了离线与并发两条分支，T25 只操作离线夹具，盘根始终挂在 `desktop/.accept-vol`，真实 `\\dabadoc` 仍然一个字节都没碰）。

## 一、结论与范围

**一句话结论**：桌面前端与 Rust 后端在语义、编译、静态分析与首屏体积四个维度上都从「有硬伤」恢复成「全绿」——集成测试由编译不过转为全通过、clippy pedantic 归零、首屏 JS 缩小 93.3%、全部样式迁移到 BoardUI 语义 token 且视觉等价；随后又把 T3 遗留的 10 处「async fn 里做同步文件操作」全部搬到阻塞线程池，异步运行时不再被网络盘 IO 卡住；最后把 4 个 god module（`commands.rs` 2744 / `process.rs` 2075 / `db.rs` 1562 / `admin_order.rs` 992）都拆成按职责划分的目录/子模块：`db.rs` 与 `admin_order.rs` 已彻底拆散（T17），`process.rs` 的办理链也按角色族切完（T18），`check_database` 的 233 行被拆成 9 个分段函数（`too_many_lines` allow 从 5 处降到 4 处）；命令层与文件层按职责再拆（T19，allow 4 → 3）；最后把两处「按风险面混装」的大文件拆开（T20：`commands/maintenance.rs` 747 → 根 30 + 5 个文件、`process/review.rs` 637 → 根 23 + 3 个文件）。最后把仅剩的 3 处「单个函数超 100 行」也处理掉（T21：`run` 116 → 73、`handle_connection` 141 → 73、`migrate_paths` 87 → 47），**全仓库 `too_many_lines` 豁免清零**。随后 T22 转向「加测试」——T21 之后「拆文件」与「抽私有 fn」都已用尽，能做的只剩给纯逻辑补断言：`FixKind` 的四个 key 前后端契约、`admin_order/create.rs` 的三个 T21 新助手（`move_path` / `rollback_moves` / `product_pair`）、`files/transfer.rs` 的 `ItemOutcome` 五个分支各补白盒单测，**lib 侧单测 122 → 145，全量 283 → 335 passed**（335 里含 `#[path]` include 的重复计入，真正新增的断言单元是 23 个，见 §3.16 与 §4.10）。随后 T23 回答「那能不能真碰盘」：用户批准了验收工单，但要求**不得写真实素材盘**，于是把盘根从写死的 `const VOLUMES` 改成读 `WMS_VOLUMES` 的运行时可配置入口（`src/paths.rs` 的 `volumes()` / `volumes_str()`，`src/permissions.rs` 的四个硬编码根同步改成「叶子段 + 根拼装」），再用临时目录当盘根、临时 MariaDB 当库，把「新建 → 造 24 条模板路径素材 → 路径检查 → 改名触发整目录迁移 → 清理视频源 → 删除整单」这条破坏性链路**第一次端到端真跑**，顺带把那条从 T19 起就没人执行过的**跨卷 `rename` 回退分支**也真跑了一遍（源在 `C:`、目标在 `E:`），并抓到一个真 bug：`delete_order_paths` 拿预览时的 `exists` 快照判断，父目录被整删后轮到嵌套子路径报 `os error 3`、整体中止，留下「盘删了一半、库记录还在」的中间态（见 §3.17 与 §4.11）。**T23 是全轮唯一改变了运行时行为的一轮**（除这个缺陷修复外其余仍是零行为变化）。

| 维度 | 改动前 | 改动后 |
| --- | --- | --- |
| 集成测试能否编译 | ❌ FAIL（`check --all-targets` 报 3 处 E0277 + 1 处 E0432） | ✅ PASS |
| 全量测试 | ❌ 编译不过，一个都跑不起来 | ✅ **11 二进制 404 passed / 0 failed**（T22 新增 23 个断言单元、T23 新增 `accept_it` 一个二进制、T24 在该二进制再补 2 个用例） |
| clippy pedantic | ⚠️ 157 条警告 | ✅ **0** 条 |
| 首屏 JS | ⚠️ 单 chunk 996.35 kB（gzip 305 kB），Vite 报大 chunk 警告 | ✅ 主入口 66.87 kB（gzip 20.28 kB），13 chunk，无警告 |
| 样式写法 | ❌ 裸 hex 313 处 + 自造 `--wms-*` 变量 336 处 | ✅ 语义 token，tsx 侧归零 |
| tokio worker 上的同步文件 IO | ⚠️ 16 个 async 函数直调 `std::fs`（`spawn_blocking` 仅 3 处） | ✅ 0 个（`spawn_blocking` 20 处，T20 后分布：`commands/maintenance/disk.rs` 5 / `commands/maintenance/media.rs` 2 / `commands/maintenance/scan.rs` 2 / `process/photo.rs` 2 / `commands/flow.rs` 2 / `process/review/{video,video_post,art_post}.rs` 各 1 / `process/art.rs` 1 / `commands/maintenance/permission.rs` 1 / `admin_order/create.rs` 1 / `admin_order/delete.rs` 1） |
| 前端静态检查 | ❌ 无任何 linter，只有 `tsc --noEmit` | ✅ Biome 2.6.7，64 文件 **0 error / 0 warning / 0 info** |
| god module | ⚠️ 4 个：`commands.rs` 2744 / `process.rs` 2075 / `db.rs` 1562 / `admin_order.rs` 992 | ✅ 拆成 **6 个根文件 + 30 个子模块文件**（7 组模块目录下共 36 个 `.rs`，其中 6 个正是上面那 6 个根文件自己，不重复计）。T13：两巨文件降到 1119 / 1472；T17：`db.rs` → **164**（+5 文件）、`admin_order.rs` 消失（+5 文件）；T18：`process.rs` **1472 → 440**（+5 文件）；T19：`commands.rs` **1119 → 28**（+4 文件）、`files.rs` **833 → 353**（+4 文件）；T20：`commands/maintenance.rs` **747 → 30**（+5 文件）、`process/review.rs` **637 → 23**（+3 文件）。**最大单文件 2744 → 635**（`db/health.rs`，T22 补测试后从 577 涨回来）——T20 后一度**首次出现「最大单文件 < 600 行」**，T22 又回到 635；T21 把最后 3 处超长函数抽成私有 fn，**全仓库 `too_many_lines` 豁免 3 → 0** |
| 素材盘根 | ❌ `const VOLUMES = r"\\dabadoc"` 写死在源码里，13 处直接拼路径 | ✅ 读 `WMS_VOLUMES`（`paths::volumes()` / `volumes_str()`），默认值不变；`permissions.rs` 的 4 个硬编码根改成「叶子段 + 根拼装」。**不设该变量时生产行为逐字节不变** |
| 质量门 | ❌ 8 项全靠人记着挨个跑 | ✅ `npm run verify` 一条命令（6 项默认 + 真库 + perf 各一开关） |
| 集成测试可复现性 | ❌ 需内网真库，默认全程 skip | ✅ `npm run test:db:it` 起临时 MariaDB 真跑；T23 再加 `--accept` 一个开关，连**素材盘**也换成临时目录后跑完整破坏性流程 |
| CI | ❌ 无 `.github` / `.gitlab-ci` | ⚠️ 已写好 `desktop-verify.yml`（3 job / 25 step，YAML 校验通过），但仓库非 git repo → **从未在 Actions 上真跑过**（见 §4.4） |

改动文件按任务声明的改动面统计：**Rust 22 个**（T2 的 19 个 `src/*.rs` + `build.rs` + 2 个 tests；T1 的 5 个 `tests/*_it.rs` 与 T3 的 `commands.rs` 都落在这一批里，不重复计）、**前端 21 个**（19 个 tsx + `src/styles/app.css` + `src/screens/lazy.ts` + `vite.config.ts`）；**T11/T12 再追加前端 16 个**（`src` 下 16 个 tsx/ts，SHA-256 与改动前基线逐文件比对得出）、**脚本 15 个**（`scripts/*.mjs`，含 54 处 `useTemplate` 自动修复与两个 ui-check 脚本的角色模型修正）、**配置文件 3 个**（新增 `biome.json`，改 `package.json`、`.gitignore`）。另有 `src/lib` 5 个文件只做 CRLF 行尾还原、内容字节级相同。后又追加 **T13**（Rust 侧 2 个文件拆成 5 个新模块 + `lib.rs` 注册改写，共 8 个 Rust 文件）与 **T14**（新增 `scripts/verify.mjs`、`scripts/it-db.mjs`、`scripts/it-seed.sql`，改 `scripts/clippy90.cmd`、`vite.config.ts`、`package.json`、`.gitignore`，共 7 个文件）与 **T15**（新增 `.github/workflows/desktop-verify.yml` 1 个文件，不改已有文件），又追加 **T17**（`admin_order.rs` 拆成 `admin_order/` 5 个文件、`db.rs` 保留根文件并拆出 `db/` 5 个文件，删 1 个旧文件、新增 10 个，`lib.rs` 零改动）与 **T18**（`process.rs` 拆出 `process/` 5 个子模块、`db/health.rs` 内部分段，改 2 个文件、新增 5 个，`lib.rs` 与 `tests/` 零改动）与 **T19**（`commands.rs` 拆出 `commands/` 4 个新子模块、`files.rs` 拆出 `files/` 4 个子模块，改 3 个文件、新增 8 个，**`tests/` 与前端零改动**）与 **T20**（`commands/maintenance.rs` 拆出 `commands/maintenance/` 5 个子模块、`process/review.rs` 拆出 `process/review/` 3 个子模块，改 3 个文件（两个原文件 + `lib.rs` 的 13 行注册路径）、新增 8 个，**`tests/` 与前端零改动**）与 **T21**（`lib.rs` 的 `run` 抽出 `setup_app`、`media_server.rs` 的 `handle_connection` 拆成 6 段、`admin_order/create.rs` 的 `migrate_paths` 拆成 3 段，改 3 个文件、**新增 0 个文件**）与 **T22**（`db/health.rs` 追加 `mod tests` 4 个、`admin_order/mod.rs` 追加 10 个、`files/transfer.rs` 追加 9 个，`admin_order/create.rs` 只把 `move_path` / `rollback_moves` / `product_pair` 改成 `pub(super) fn`、行数不变，改 4 个文件、**新增 0 个文件**）与 **T23**（`paths.rs` / `permissions.rs` / `video_scan.rs` / `commands/shell.rs` / `commands/maintenance/media.rs` 五处把盘根换成 `volumes()`，`admin_order/delete.rs` 修嵌套路径删除、`admin_order/{create,mod}.rs` 只放宽 `move_path` 可见性、`tests/media_it.rs` 跟改一行，新增 `tests/accept_it.rs` 与 `it-db.mjs --accept` 的 30 行，改 10 个文件、**新增 1 个文件**），合计本轮新增 1 个前端汇总模块、1 个 Biome 配置、1 条一键质量门、1 套真库测试夹具、3 个 Rust 单测、7 条 npm script、1 份 CI 工作流定义、**1 个验收集成测试与 1 个 `--accept` 开关**、7 组模块目录（共 36 个 .rs 文件，其中 6 个是根文件本身），本轮**无删除功能、无 API 契约变更**（T23 新增的 `WMS_VOLUMES` 是可选环境变量，不设时行为与改动前完全一致；`paths::VOLUMES` 常量被 `paths::volumes()` 取代，仓库内 13 处调用点已全部跟改，`tests/` 里唯一的那处也一并对齐）；唯一的依赖新增是 devDependency `@biomejs/biome ^2.6.7`（不进运行时包）。

> 说明：`desktop/` 整个目录本身就是 2026-11-13 当天建立的，所以 `find -newermt` 无法区分「改动」与「初始创建」；上面的文件数按各任务实际交付的改动清单统计。

## 二、前后数据对照表

所有数字均来自本轮实测（cargo 走 `scripts/cargo90.cmd` 固定 1.90.0 工具链）。

### Rust 后端

| 项 | 命令 | 改前 | 改后 | 结论 |
| --- | --- | --- | --- | --- |
| 全目标编译 | `cargo check --all-targets` | FAIL（E0432 + 3× E0277） | exit 0，`Finished in 5.39s`，warning/error 0 | **红转绿** |
| 单元测试 | `cargo test --lib` | 117 passed | **145 passed** / 0 failed（T3 +3、T9 +2、**T22 +23**：`FixKind` 4 / 迁移助手 10 / `ItemOutcome` 9） | **+28** |
| 全量测试 | `cargo test --all-targets` | 编译不过 | **404 passed / 0 failed / 0 ignored**（11 个二进制；T24 后 `accept_it` 69，其余同上） | **红转绿** |
| clippy pedantic | `clippy --all-targets -- -W clippy::pedantic` | **157** warning | **0** | **归零** |
| 阻塞池调用数 | `grep -c spawn_blocking src/*.rs` | 3（全在 `commands.rs`） | **20**（T20 后按模块：`commands/maintenance/disk.rs` 5 / `commands/maintenance/{media,scan}.rs` 各 2 / `process/photo.rs` 2 / `commands/flow.rs` 2 / `process/review/{video,video_post,art_post}.rs` 各 1 / `process/art.rs` 1 / `commands/maintenance/permission.rs` 1 / `admin_order/{create,delete}.rs` 各 1） | **异步运行时不再被磁盘 IO 占用** |
| god module 行数 | `wc -l` | 4 个文件合计 **7373** 行（`commands.rs` 2744 / `process.rs` 2075 / `db.rs` 1562 / `admin_order.rs` 992） | 6 个根文件 **1038** 行（`process.rs` 440 / `files.rs` 353 / `db.rs` 164 / `commands/maintenance.rs` 30 / `commands.rs` 28 / `process/review.rs` 23）+ **30 个子模块文件 8289 行** = 9327（+1954，主力是 7 组模块目录的 `//!` 文档头、import 清单与 re-export 表，以及 T22 新增的 23 个单测共 406 行） | **最大单文件 2744 → 635（T20 时一度 577）；4 个 god module 的根文件全部瘦到 500 行以内** |
| 集成测试真库 | `npm run test:db:it` | 需内网真库，默认全程 skip | **起临时 MariaDB 真跑，404 passed / 0 failed** | **可复现** |
| 次级 god module（T17） | `wc -l src-tauri/src/**/*.rs` | `db.rs` 1562 / `admin_order.rs` 992 | `db.rs` **164** + `db/` 5 个文件（1644 行）；`admin_order/` 5 个文件（1050 行） | **这两个文件拆完最大碎片 524 行（`db/health.rs`）；行为零变化** |
| 办理链与库体检（T18） | `wc -l src/process.rs src/db/health.rs` | `process.rs` 1472 / `db/health.rs` 524（内含 `check_database` 单函数 233 行 + `too_many_lines` allow） | `process.rs` **440** + `process/` 5 个新文件（1131 行）；`db/health.rs` **577**，`check_database` 只剩编排 ≈50 行，**`too_many_lines` allow 移除** | **全仓库 `too_many_lines` allow 5 → 4 处；行为零变化** |
| 命令层与文件层（T19） | `wc -l src-tauri/src/{commands,files}.rs src-tauri/src/{commands,files}/*.rs` | `commands.rs` 1119（压着 14 个命令 + 25 个单测）/ `files.rs` 833（含 116 行 `transfer_with_progress` + `too_many_lines` allow） | `commands.rs` **28** + `commands/` 新增 4 个文件（`board` 289 / `shell` 172 / `state` 253 / `tests` 403）；`files.rs` **353** + `files/` 新增 4 个文件（`inventory` 64 / `transfer` 241 / `reject` 69 / `media` 182）；`transfer_with_progress` 的逐条目分支抽成 `transfer_item` 后 **allow 移除** | **最大单文件 1119 → 747；全仓库 `too_many_lines` allow 4 → 3 处；行为零变化** |
| 管理员运维与审核链（T20） | `wc -l src-tauri/src/commands/maintenance.rs src-tauri/src/process/review.rs` | `commands/maintenance.rs` 747（13 条命令 + 素材白名单 + 扫描导出 + 权限盘查挤在一个文件）/ `process/review.rs` 637（三条后期审核链） | `commands/maintenance.rs` **30** + `commands/maintenance/` 5 个文件（`media` 260 / `disk` 195 / `create` 163 / `scan` 94 / `permission` 74，合计 786）；`process/review.rs` **23** + `process/review/` 3 个文件（`art_post` 278 / `video` 196 / `video_post` 177，合计 651） | **最大单文件 747 → 577；`too_many_lines` allow 仍 3 处（没有新增）；行为零变化** |
| 三处超长函数（T21） | `wc -l` + `grep -c allow\(clippy::too_many_lines\)` | `lib.rs` 的 `run` 116 行 / `media_server.rs` 的 `handle_connection` 141 行 / `admin_order/create.rs` 的 `migrate_paths` 87 行，三处各挂一条 allow | `run` **73** 行（抽出 `setup_app` 47 行）+ `handle_connection` **73** 行（抽出 `read_request_head` 19 / `RequestHead` 21 / `resolve_range` 19 / `write_unsatisfiable` 10 / `write_response_head` 22 / `stream_body` 22）+ `migrate_paths` **47** 行（抽出 `move_path` 14 / `rollback_moves` 5 / `product_pair` 22） | **全仓库 `too_many_lines` allow 3 → 0；`src/` 里再没有「待拆分」标记；行为零变化** |
| 白盒单测（T22） | `cargo test --lib` / `--all-targets` | 122 lib / 283 全量；`db/health.rs` **0 个测试**，`migrate_paths` 只有「相同 key → 空操作」一条，`ItemOutcome` 的五个分支没有逐条断言 | 145 lib / **335** 全量；`FixKind` 4 / `move_path`+`rollback_moves`+`product_pair` 10 / `transfer_item` + `is_equivalent` + `stays_inside` 9 | **+23 个断言单元；改 4 个文件、新增 0 个文件、0 个 `#[allow]`** |
| 破坏性链路验收（T23） | `node scripts/it-db.mjs --accept` | 此前从未对任何盘根跑过「建单 → 迁移 → 清理 → 删除」整链；跨卷 `rename` 回退分支从 T19 起无人执行 | 临时盘根 `desktop/.accept-vol` + 临时 MariaDB，一条 `#[tokio::test]` 串完 7 步；`accept_it` **67 passed**（含被 include 的 `admin_order` 22 / `paths` 7 / `permissions` 5 / `video_scan` 4 等），全量 335 → **402** | **首次真跑；顺带抓到 `delete_order_paths` 的快照 `exists` 缺陷并修复（§3.17）** |
| 离线与并发加固（T24） | `node scripts/it-db.mjs --accept` | 盘根离线时删除会「库已删、盘还在」，编辑会「库已改名、目录没搬」；并发删除会因 Windows `os error 5` 整体中止 | 新增 `permissions::volumes_reachable` / `require_volumes` 预检，删除/编辑/清理/删路径四类动作接入；`remove_target` 对 `PermissionDenied` 做 100 ms × 20 次重试并复查存在性；`update_order` 在 UPDATE 影响 0 行或 SQL 失败时回滚已迁移目录；验收补 2000 文件 + >260 字符深路径；`accept_it` 67 → **69**，全量 402 → **404** | **库与盘不再会因离线/并发而单向不一致；并发用例首跑真的复现了 `os error 5`（§4.12）** |

**测试计数的口径修正**：T6/T9 报告里写的「285 passed」是按 `grep -oE 'ok\. [0-9]+ passed' | awk` 求和得出的，该正则对 `0 passed` 那一行（main 二进制不含测试）会丢位，实际按逐行 `test result:` 读数为 **283**（122 lib + 0 main + 23 dashboard + 24 db_check + 23 dict + 23 logs + 23 media + 23 perf + 10 report + 12 video_scan）。T13/T14 后重跑仍是 283，本文档统一改用 283。T22 后为 **335**（145 lib + 0 main + 27 dashboard + 28 db_check + 27 dict + 27 logs + 32 media + 27 perf + 10 report + 12 video_scan）；比 283 多出的 52 里有 **29 是 `#[path]` include 造成的重复计入**（5 个 include `../src/db.rs` 的测试各 +4、`media_it` include `../src/files.rs` 后 +9），真正新增的断言单元只有 23 个。T23 再加一个 `accept_it` 二进制（67 passed，其中 3 个是它自己的验收用例、其余 64 个来自 `#[path]` include 进来的 `admin_order` 22 / `paths` 7 / `permissions` 5 / `video_scan` 4 / `files` / `progress` / `orders` / `db` 等），全量因此变成 **402**；**「402」同样不能当覆盖率读**——它只是「同一批断言在不同二进制里又跑了几遍」的算术和，`accept_it` 真正独有的断言只有 3 个。

clippy 计数自证：用 `CARGO_INCREMENTAL=0` 强制重编（`Compiling workorder-desktop … 34.61s`）后仍为 0；再以同参数追加 `-W clippy::unwrap_used` 作对照跑得 116 条，证明 JSON 计数链路真实有效，0 不是假 0。

### 前端

| 项 | 命令 | 改前 | 改后 | 结论 |
| --- | --- | --- | --- | --- |
| 类型检查 | `npm run typecheck` | exit 0 | exit 0，0 诊断 | 持平 |
| 打包 | `npm run build` | 17.52s，主入口 996.35 kB（gzip 305） | 15.65s，主入口 66.87 kB（gzip 20.28），**−93.3%** | **大幅改善** |
| 大 chunk 警告 | 同上 | `Some chunks are larger than 500 kB` ×1 | **0 条** | **消除** |
| chunk 数 | 同上 | 1 个 js | **13 个 js** | 改善 |
| 最大 chunk | 同上 | 996.35 kB | 377.95 kB（`boardui-vendor`） | 改善 |
| CSS | 同上 | 180.47 kB | 184.50 kB（+4.03 / +2.2%） | 略增（见 §4.1） |
| 静态检查 | `npm run lint`（Biome） | 无此工具 | **0 error / 0 warning / 0 info**（T12 时 62 文件，T14/T19 新增两个脚本后为 **64 文件**，~100 ms） | **新增门禁** |
| 首屏节点 | `perf:guard` | ROW_NODES 30 / TOTAL_NODES 960 | 同 | 持平 |
| 一键质量门 | `npm run verify` | 无 | **6 项全绿 / 41.8 s**（含 build 与 cargo test） | **新增门禁** |
| UI 交互回归（T25） | `node scripts/ui-check-*.mjs`（需离线 dev server） | 自 T11 后未全量复跑；首跑 4 个失败 | **19 个脚本全绿**，`perf-guard` 1324 ms / 30 / 963 全达标 | **首次形成前端回归基线** |
| UI 回归自动化（T26/T28） | `npm run test:ui` | 关键脚本需手动起 dev server，且依赖 `.mimosa` 临时入口 | **一条命令 6/6**（T28 加合并审批一条），自带离线 server 与清理；`verify --with-ui` 7 项全绿 | **进入门禁，可在 CI 复跑** |

`dist/assets` 实际落盘（2026-11-13 22:07）：

```
index-BZKkn-Ph.js          66 870 B   主入口
index-BLqzZkKe.js           1 288 B   启动引导
boardui-vendor-*.js       377 945 B   BoardUI / react-aria 体系
react-vendor-*.js         221 876 B   react / react-dom / scheduler
DashboardScreen-*.js      135 831 B   仪表盘（含表格与筛选）
motion-vendor-*.js        126 687 B   motion 动画
SettingsCenter-*.js        25 902 B   设置中心（懒加载）
types-*.js                 12 312 B
LoginScreen-*.js           11 648 B   登录页（懒加载）
ReportCenter-*.js           8 219 B   报告中心（懒加载）
DbCheckPanel-*.js           7 271 B   数据库检查（懒加载）
VideoScanPanel-*.js         7 182 B   视频扫描（懒加载）
LogsCenter-*.js             6 887 B   日志中心（懒加载）
index-CKxUWxll.css        184 425 B   样式
dist 合计                   1.2 MB
```

> T12 收尾时又重跑一次 `npm run build`（8.40 s），13 chunk 结构不变，主入口 `index-meU1jPu2.js` **66 894 B**、`DashboardScreen-D7tssgiv.js` **136 840 B**、`index-CaQHKmxC.css` **184 496 B**；上面那份 22:07 的清单是 T4 当时的落盘快照，仅 hash 与逐字节数随 T12 的 tsx 改动小幅变化，chunk 划分未变。

性能守门（`scripts/perf-guard.mjs`，本机 msedge，注入假 Tauri 桥）：三次跑 `ROW_NODES 30 ≤ 120`、`TOTAL_NODES 960 ≤ 3000` 全部达标；首跑冷启 3208 ms 略越 3000 ms 阈值，第 2/3 跑 2327 / 2026 ms 通过——属预热后的稳定态，判定持平。

## 三、改动逐项说明（T1–T5 主体 + T9 追加 + T11–T23 追加）

### 3.1 T1 · 修复集成测试编译失败

**问题**：5 个集成测试（`dashboard_it` / `db_check_it` / `dict_it` / `logs_it` / `perf_it`）用 `#[path = "../src/db.rs"] mod db;` 直接拉源文件，而 `db.rs:12` 有 `use crate::orders::{feature_enabled, system_setting};`，测试 crate 里根本没有 `orders` 模块，于是 `E0432: unresolved import crate::orders`，连带 `db.rs:1470` 的 `let raw_token = system_setting(pool, "api_token").await;` 报 3 处 `E0277`（`str` 尺寸未知）。结果 `cargo test --all-targets` 连编译都过不去，8 个集成测试实际是死的。

**做法**：只动测试文件，每个文件在 `mod progress;` 之后补 3 行（注释 + `#[path]` + `mod`）：

```rust
// db.rs 依赖 crate::orders（系统设置 / 工单字段写库层），测试里一并拉进来才能解析
#[path = "../src/orders.rs"]
mod orders;
```

落点：`tests/dashboard_it.rs:19`、`tests/db_check_it.rs:22`、`tests/dict_it.rs:17`、`tests/logs_it.rs:17`、`tests/perf_it.rs:20`。

`orders.rs` 自身不依赖 `crate::` 任何模块（只有 `type Str = String` 与两个 SQL 助手），所以不会引出连锁模块图。生产代码零改动，`src/db.rs` 的 mtime 仍是改动前，`E0277` 随 `orders` 解析成功自动消失，未加任何类型标注。

**验证**：`cargo check --all-targets` exit 0（红转绿）；`cargo test --all-targets` 281 passed；无 `WMS_DB_IT` 时 5 个 `*_it` 走 `tests/dashboard_it.rs:33-35` 的 `eprintln!(…) + return` 优雅跳过（不 panic、不连库）。

### 3.2 T2 · clippy pedantic 157 → 0

**问题**：`clippy::pedantic` 157 条，集中在「文档项缺反引号」54 条、冗余闭包 17 条、`format!` 结果拼接到已有 `String` 11 条、缺尾 `;` 6 条、`i64→f64` 精度转换 6 条、按值传未消费参数 5 条，另有 2 个函数超长。

**做法**：21 个文件净 +264 行，全部是等价变换，不改语义：

- `|_|` → `|()|`、`is_some_and` 替代 `map_or(false, …)`、`PoisonError::into_inner` 替代 `unwrap()`、`f64::midpoint`
- `writeln!(buf, …)` 替代 `push_str(&format!(…))`（11 处）
- `i64::try_from(x).unwrap_or(i64::MAX)` 替代 `as f64` 的精度隐患
- `eq_ignore_ascii_case` 替代 `to_lowercase()` 比较
- 唯一签名变化：`process.rs::edit_context` 从 `async fn -> Result<EditContext, Str>` 改为 `pub fn -> EditContext`（函数体内根本没有 `.await`），唯一调用点 `commands.rs:1348` 的 `"edit": process::edit_context(&order)` 去掉 `.await?`，行为完全等价。
- 24 处 `#[allow]` 全部带中文理由，没有一条是「为了让警告消失」的裸压制：`too_many_lines` ×5（保留 god module，见 §7）、`cast_precision_loss` ×4、`needless_pass_by_value` ×4（Tauri IPC 必须按值接收）、`float_cmp` ×4、`case_sensitive_file_extension_comparisons` ×2 等。

**踩坑（重要）**：`cargo clippy --fix` 在这个仓库**不可用**——没有 VCS，它直接拒绝（`no VCS found … pass --allow-no-vcs`）。手工套用 JSON 建议时，若按字节偏移拼接，`doc_markdown` 会在中文注释里算出错误的 span，把 10 行文档注释的反引号搅坏（`commands.rs:1977`、`config.rs:52`、`db.rs:609/610/797`、`orders.rs:222`、`process.rs:275/804/964/1674`），已逐行人工修复。**后续任何人再跑自动 fix 前必须先备份并复查反引号配对**。

### 3.3 T3 · async 命令里的阻塞文件 IO 移出 tokio worker

**问题**：`video_scan_sources` 在 `pub async fn` 里同步调用 `video_scan::scan_video_sources()`（内部是递归 `std::fs::read_dir`，网络盘慢时数百毫秒到数秒），会把 tokio worker 占死，同一运行时上的其它命令全部排队；`video_scan_export` 更糟——调了两次扫描，还在 async 上下文里同步 `std::fs::write`。

**做法**：只改 `src-tauri/src/commands.rs`（`video_scan.rs` 一行未动，仍是 `pub fn scan_video_sources()`）：

- `video_scan_sources`（`:2054-2066`）→ `tauri::async_runtime::spawn_blocking(crate::video_scan::scan_video_sources)`，`JoinError` 用 `.map_err(|err| format!("扫描线程异常: {err}"))` 转 `String`（`:2074`），无 `unwrap`。
- `video_scan_export`（`:2118-2132`）→ 一次 `spawn_blocking(move || export_scan_report(&dir, is_txt))`（`:2139`），并新增两个私有同步 fn：
  - `export_scan_report(dir, is_txt)`：**只扫描一次**，再交下游；
  - `write_scan_report(report, dir, is_txt)`：选格式 + 写盘。
- 扫描次数 **2 → 1**；三条用户可见文案逐字保留，且「先判空报表、再判目录」的顺序不变：
  - `:2108` `"当前没有可导出的扫描结果"`
  - `:2112` `format!("导出目录不存在：{}", dir.display())`
  - `:2121` `format!("写入导出文件失败: {err}")`
- 新增 3 个单测，只写 `std::env::temp_dir()`，绝不碰素材盘：`commands.rs:2596 export_keeps_empty_report_message`、`:2604 export_keeps_missing_dir_message`、`:2619 export_writes_selected_format_into_temp_dir`（断言 rows、csv 带 BOM、txt 含「无原始素材备份工单列表」）。

改后 `commands.rs` 共 3 处 `spawn_blocking`：`:2072`、`:2139`、`:2192`（最后一个是原有的 `permissions::check_all`）。**这是 T3 收尾时的口径；T9 追加治理后为 12 处，见 §3.6。**

**未做（T3 当时）**：同样的模式在另外 10 处 async 命令里仍然存在，本轮没有扩大改动面。**这部分已在随后追加的 T9 中全部治理完毕，见 §3.6 与 §7.1。**

### 3.4 T4 · 前端代码分割（996 kB → 13 chunk）

**问题**：`DashboardScreen.tsx:62-66` 同步 import 了 LogsCenter / SettingsCenter / VideoScanPanel / DbCheckPanel / ReportCenter，`App.tsx` 又同步 import 了 DashboardScreen / LoginScreen，全项目无 `React.lazy` / `Suspense`，于是全站压成单个 996 kB chunk，1400×900 窗口首屏要等整包解析。

**做法**（4 文件）：

1. 新增 `src/screens/lazy.ts`：5 个二级页统一定义 `React.lazy(() => import("./X").then((m) => ({ default: m.X })))`（这几张文件都是 named export，必须适配 `default`），导出 `LazyLogsCenter` / `LazySettingsCenter` / `LazyVideoScanPanel` / `LazyDbCheckPanel` / `LazyReportCenter`。
2. `DashboardScreen.tsx`：把原 `:668-676` 的三元链整条包进 `<Suspense fallback={<PageFallback />}>`（`PageFallback` 在 `:164`，用 `bg-background-tertiary-default` / `bg-accent-500` / `border-border-secondary`，即本身已是语义 token）。
3. `App.tsx`：LoginScreen / DashboardScreen 改 lazy；`BootScreen` 保持同步，正好作为根 `Suspense` 的 fallback（避免 fallback 自己也要加载）。
4. `vite.config.ts`：新增 `manualChunks(id)` 函数：先判 `node_modules`，用 `id.split("\\").join("/")` 归一化（不写死任何绝对路径），取到包名后按 `react-vendor` / `boardui-vendor`（含 `@react-aria` / `@react-stately` / `@react-types` / `@internationalized` 等 scope）/ `motion-vendor` 分堆。vendor 内容不随业务代码变，浏览器也能并行拉取。

**踩坑**：`manualChunks` 里写正则字面量会让 esbuild 解析 `vite.config.ts` 时直接报 `X [ERROR] Syntax error "/" vite.config.ts:39:33`——改用字符串切分。

**验证**：`npm run build` exit 0，13 chunk，主入口 66.87 kB，500 kB 警告消失；`typecheck` 0 诊断。

### 3.5 T5 · 裸 hex / `--wms-*` 迁到 BoardUI 语义 token

**问题**：`AGENTS.md` 明确禁止裸色值与自造色板，但实际 `*.tsx` 里裸 hex 313 处、`var(--wms-*)` 336 处（`--wms-*` 是照搬 PySide6 旧色板的自定义变量），组件写法与 BoardUI 体系完全脱节，主题/暗色/状态色都靠人肉对色号。

**做法**：18 个 tsx + `src/styles/app.css` 共 20 文件（另有 4 个 `src/lib` 文件只做 CRLF 行尾还原，内容字节级相同）。

映射表：

| 旧变量 | 新语义 token |
| --- | --- |
| `--wms-bg` | `bg-background-full` |
| `--wms-card` | `bg-background-primary-default` |
| `--wms-input` | `bg-background-tertiary-default` |
| `--wms-border` | `border-separator-border` / `border-border-button-default` |
| `--wms-accent` | `accent-500` 家族（浅色文字用 `accent-300`） |
| `--wms-text` | `text-text-primary` |
| `--wms-text-dim` | `text-text-secondary` |

- 状态色统一归到 `status-rose` / `status-lime` / `status-yellow` / `status-orange` / `status-cyan` / `status-purple`，依据是 BoardUI 自家 `chip.tsx` 的官方用法。
- 18 处字符串拼接改为 `cx()`（BoardUI 提供的类名合并工具），避免 Tailwind 类冲突时行为不确定。
- 字号 `text-[11/12/13/14px]` 收敛到复合排版类 `text-caption-2-*` / `text-caption-1-*` / `text-body-2-*` / `text-body-*`。
- 零引用的 `--fs-*` / `--r-*` 刻度整套删除（改用 BoardUI 的 `text-*` 复合类与 `rounded-*`）。

**结果口径（务必按这个写法引用，不要简写成「hex 归零」）**：

- 6 位 hex 在 `*.tsx`：**0** 处
- 3 位 hex 在 `*.tsx`：**2** 处，均为 `src/screens/LoginScreen.tsx:111-112` 的 `#000`，位于 `maskImage` / `WebkitMaskImage` 的 `radial-gradient(…, #000 25%, transparent 78%)`——这是遮罩的 alpha 停点，不是颜色值，token 化会破坏遮罩语义，因此保留。
- `var(--wms-*)` 在 `*.tsx`：**0** 处
- `src/styles/app.css`：保留 7 个 `--wms-*` 定义（`:29-35`），并在 `:20` 加注释标注 `兼容别名（deprecated，仅为过渡保留）`；hex 计数 20（含定义值本身与注释）。这些变量现已降级为「桥接层」，只剩两处非组件消费方在用：① 本文件 `.dark` 块把 BoardUI 语义 token 桥接回深色基线；② 本文件里 `body`、滚动条、工单表格、弹窗底部分隔线等原生 CSS 规则。等这些原生规则也迁完后可整块删除。
- 语义类在 `src` 全量使用约 637 处（`bg-background-*` / `text-text-*` / `border-*` / `accent-*` / `status-*`）。

**视觉等价证据**（这是本轮最有价值的方法论）：

1. 起 before / after 两套 dev server，各截 9 屏（`devlogs2/t5/before2`、`after2`）。
2. 逐元素 dump 比对 6 屏共 **1388 个元素**的 `fontSize` / `lineHeight` / `letterSpacing` / `fontWeight` / `height` / `width` —— **全 0 差异**。
3. 像素 diff：`>24` 阈值最大 0.76%；`>60` 阈值除 0.06% 两例外全 0；`10-admin-dialog` 的 h/w 抖动在**同一份代码**上也能两次复现，确认是 BoardUI `Modal` 的测量时序而非本次改动引入。

### 3.6 T9 · T3 遗留的同步文件 IO 全部搬出 tokio worker（16 个 async 函数 / 新增 17 处 `spawn_blocking`）

**问题**：T3 只治理了视频扫描 2 个命令，`commands.rs` 与 `process.rs` 里另有 **16 个** `pub async fn` 在 tokio worker 线程上直接做同步文件操作（递归 `read_dir`、`canonicalize`、整目录 `rename`/`copy_dir_all`、递归删除）。生产环境素材盘是 `\\dabadoc` 网络盘，单次目录遍历常在几十到几百毫秒，最重的路径检查要 walk 整棵工单目录——这些全都会把异步运行时占死，表现为「点一个按钮，整个界面其它请求排队」。

**做法**：沿用 T3 同一条原则——**同步 IO 抽成普通 `fn`，async 只留一层 `spawn_blocking` 薄壳**；`JoinError` 一律 `.map_err(|err| format!("…线程异常: {err}"))` 转 `String`；所有面向用户的中文错误文案、判定顺序逐字不动。

| 原阻塞点 | 拆法 |
| --- | --- |
| `admin_order::path_report`（async，walk + 查库混在一起） | 拆为 `order_log_rows`（async，只跑 `SELECT action_type, details FROM mcs_by_takuya_logs WHERE order_id = ?`）+ `inspect_paths`（sync，纯 walk）。命令里先 `await` 日志，再 `spawn_blocking(inspect_paths)` |
| `admin_order::update_order`（async，改名触发整目录迁移 + 失败回滚） | 抽出 `pub fn migrate_paths(old, new_key, old_product_path) -> Result<MigrationOutcome, Str>`，**纯磁盘**、无 `.await`；`update_order` 里 `spawn_blocking` 调它，拿到结果后才走 SQL。`too_many_lines` 的 allow 一并挪到 `migrate_paths` 上 |
| `admin_order::delete_order`（async，递归删 + 删库） | 拆为 `delete_order_paths`（全部 fs）+ async `delete_order`（先 `spawn_blocking` 删文件，成功后再 `DELETE`）。用 `??` 让「线程崩了」与「业务失败」分层 |
| `review_media_files` 500 文件递归列举 | 整个 roots 循环（`list_media` + 目录收集）搬进闭包，返回 `(dirs, collected)`；`truncated`/`truncate` 逻辑不动 |
| `delete_checked_path` 递归删除 | `spawn_blocking` + `??`；`key` / `args.path` 先 clone 给闭包，审计日志仍用原值 |
| `clean_video_source` 逐文件搬移 | `spawn_blocking`（`fs_key` 克隆，`key` 留给日志） |
| `delete_preview` / `clean_preview` | 函数体收敛成一个 `spawn_blocking` 表达式 |
| `preview_media_file` 的白名单解析 + `canonicalize` | 解析循环移入 `spawn_blocking`，命中后回异步侧做 `asset_protocol_scope().allow_file` 与媒体服务器登记；`last_err` 种子串 `"文件不存在"` 保留 |
| `path_permission_check` 的 `expand_targets` / `share_reachable` | 原本只有 `check_all` 在阻塞池里；改为 expand → check_all → share_reachable 三步合并进**同一个** `spawn_blocking`，少跨一次线程边界 |
| `process::photo_context`（8 个摄影师目录） | 目录收集 + 8 次 `scan_stock` 进闭包，`feature_enabled` 留在异步侧 |
| `process_context` 的 `ROLE_OPS/SALES` 待领取扫描、`ROLE_EDIT` 的 5 目录 | 就地 `spawn_blocking`；`edit_context` 保持同步 `fn`，调用点传 `order.clone()` 进闭包 |
| `process::photo_upload` 上传前「数一遍目录」 | `scan_stock` 进闭包；「目录为空 → 报错」的文案与位置不变 |

顺手一并治理（不在原清单，但同属「async 里做同步 fs」）：`process::art_context`、`art_post_review_context`、`video_review_context`、`video_post_review_context` 四处上下文里的 `scan_stock` 全部搬进阻塞池。

**结果**：`spawn_blocking` 从 3 处增到 **20** 处（T9 时刻的分布是 `commands.rs` 12 / `process.rs` 6 / `admin_order.rs` 2；T13 拆分后按模块重新分布为 `commands/maintenance.rs` 10 / `commands/flow.rs` 2 / `process.rs` 3 / `process/review.rs` 3 / `admin_order.rs` 2，总数不变）；`grep "std::fs"` 在 `src/*.rs` 中剩下的调用点全部落在同步 `fn` 或单测里。规模变化：`commands.rs` 2694 → **2744** 行、`process.rs` 2019 → **2075** 行、`admin_order.rs` 907 → **992** 行（拆函数带来的薄壳与中文注释）。

**验证**：`cargo check --all-targets` exit 0；`cargo test --lib` **122 passed**（基线 120 + 新增 2 个单测，无回归）；`cargo test --all-targets` 10 二进制 **283 passed** / 0 failed；`clippy --all-targets -- -W clippy::pedantic` 仍 **0** 条。三处编译期问题当场修掉：`order_path_delete` 的 `key` / `args.path` 移动后仍被日志借用（改 clone）、`review_media_files` 的 `collected` 需要 `mut`（改 `let (dirs, mut collected)`）、`migrate_paths` 抽出后 `update_order` 的 `too_many_lines` 标记需随之迁移。

### 3.7 T11/T12 · 工程化补齐：.mimosa 清理 / Biome 引入并清零 / 失效 UI 脚本修复

> 这三件事都属 §7.3「其他未做项」，在 T9 验收通过后按依赖顺序做：先清污染目录（④），再引入 Biome 建立基线（②），最后修 UI 脚本（⑦）。**未新建团队任务，由 captain 直接执行**（同 §八.9 的原因）。

**① `.mimosa` 状态目录污染（§7.3 ④）**

4 处实测体积：`./.mimosa`（6.1 M）、`./desktop/.mimosa`（1.3 M）、`./desktop/src-tauri/.mimosa`（864 K）、`./desktop/src-tauri/src/.mimosa`（**32 K，直接躺在源码目录里**）。

处理原则：**只清源码目录里那份，其余三处保留**。前两处是工具运行期状态目录，根 `.gitignore` 本来就忽略 `.mimosa/`；`src-tauri/src/.mimosa` 才是真正该消失的——它把 6 个 hook-state json（`sess_*.json`）与 2 个 `.baseline/*.source` blob 塞进了 Rust 源码树。

- 先 `cp -r` 到 `/tmp/mimosa_quarantine/src_mimosa_20261107`（6 文件逐个校验）再 `rm -rf`，可回滚。
- `desktop/.gitignore` 末尾追加（用 `newline='\n'` 写，`cat -A` 复核行尾）：

  ```
  # 工具状态目录（含 hook-state / 历史报告，绝不提交）
  .mimosa/
  ```

**② 引入 Biome 并建立基线（§7.3 ② 的前半）**

`npm i -D @biomejs/biome` → **2.6.7**。新增 `desktop/biome.json`（69 行）：

- `files.includes`：`src/**`、`scripts/**/*.mjs`、`vite.config.ts`、`*.json`，排除 `src-tauri/target`、`dist`、`.mimosa`、`devlogs`、`src-tauri/gen`。
- `formatter.enabled = false` —— **刻意不引入格式化**，否则一次 `--write` 会动 6000 行既有代码，把「质量门」变成「大规模重排」。
- `linter.rules.preset = "recommended"`；两个 override：`scripts/**/*.mjs` 关掉 `suspicious.noConsole` 与 `performance.useDomNodeTextContent`（Playwright 脚本读 `innerText`、打日志是刻意的），`src/**` 把 `style.useConst` 提到 `error`。
- `css.parser.tailwindDirectives = true`。

基线实测（`--reporter=summary`，当时 62 文件 / 110 ms）：**51 errors / 34 warnings / 59 infos**。错误聚类：`useExhaustiveDependencies` 17、`noLabelWithoutControl` 15、`noArrayIndexKey` 7、`useButtonType` 4、`useKeyWithClickEvents` 3，其余 5 条。

> 配置期两个坑：`files.includes` 的忽略目录**不能写 `/**`**（写了报 `suspicious/useBiomeIgnoreFolder` ×5，`biome migrate --write` 会自动改成目录写法）；`recommended: true` 在 2.6 已 DEPRECATED，须写成 `rules.preset: "recommended"`（`biome migrate` 会把它降级成 `"none"`，需手动改回）。

**③ Biome 清零（§7.3 ② 的后半 → 51 errors / 34 warnings / 59 infos 全部归零）**

按「先自动、再手工」两轮：

- 自动轮：`npx biome lint --write --unsafe --only=style/useTemplate` 一次修掉 54 条 `useTemplate`（`Fixed 19 files.`）。**关键：`useTemplate` 属 unsafe fix，不加 `--unsafe` 时 `--write` 只报 `Found 54 infos / No fixes applied`。**
- 手工轮，按规则分四组：

| 规则 | 条数 | 修法 |
| --- | --- | --- |
| `noLabelWithoutControl` | 15 | `<label>` → `<span>`（这些是「堆叠 label」，子控件自带 `aria-label`，本来就没有 `htmlFor` 关系；改成 `htmlFor` 会牵动 t5 实测过的控件高度 52.5→56 px，不划算）。`<label>` 全库 16 → 1（`VideoScanPanel.tsx:87` 包 checkbox 的那处不报错，未动） |
| `useExhaustiveDependencies` | 17 | 组件内 `const load = async () => …` 改 `useCallback` + `useEffect(…, [load])`；`reloadKey` 这类纯触发器用 `void reloadKey;` 声明式读取；`SettingsCenter` 那处**故意**只在挂载加载一次的，换成 `// biome-ignore lint/correctness/useExhaustiveDependencies: 挂载时只加载一次` 并删掉原 `eslint-disable` 注释（Biome 不认 ESLint 注释）。特别地 `ProcessDialog` 的 `photographer` 是表单状态，进依赖会被重载覆盖手选 → 改 `setPhotographer((prev) => prev \|\| matched \|\| "")` 把它从依赖里摘出 |
| `noArrayIndexKey` | 7 | 不退回 `index` key，而是**「内容 + 出现序号」**派生唯一 key（见 §八.10） |
| `useButtonType` / `useKeyWithClickEvents` / `useSemanticElements` / `useAriaPropsSupportedByRole` / `noStaticElementInteractions` / `useMediaCaption` / `noExplicitAny` / `noNonNullAssertion` / `noUnused*` | 12 | 补 `type="button"`；可点击的 `<img>`/`<section>` 改原生 `<button>`（`role="button" + tabIndex + onKeyDown` 的组合会被 `useSemanticElements` + `noNoninteractiveElementToInteractiveRole` 连拦两条，只有原生元素才真清零）；`role="group"` 容器改 `<fieldset>` + `<legend className="sr-only">`（`getByRole("group")` 仍可寻，脚本零回归）；`PageFallback` 的 `div` 补 `role="status"`；`report!` 改可选链；`getElementById("root")!` 改显式判空抛错；两条确属设计意图的加 `biome-ignore`（视频无字幕轨、放大遮罩是纯遮罩） |

- 接进 npm scripts：`"lint": "biome lint ."`、`"lint:fix": "biome lint --write ."`、`"check": "npm run typecheck && npm run lint"`（`package.json` 是 CRLF + UTF-8，用 python 字节读写避免行尾漂移）。

结果：`npx biome lint` → **Checked 62 files，无任何 `Found …` 行，exit 0**；`npx biome lint --reporter=summary` 尾部只剩 `No fixes applied.`；`npm run lint` 走通。

**④ 两个失效 UI 脚本（§7.3 ⑦）**

根因不是脚本 bug，而是**角色模型没跟上服务端**：脚本以「采购」身份点「办理此工单」，而 `src/lib/types.ts:220` 的 `PROCESS_ORDER_ROLES` 不含采购（`commands.rs:1331` 上方注释写明「采购只建单，不参与办理链」）。修法是让脚本对齐真实权限，而不是放宽前端。

- `scripts/ui-check-logtoggle.mjs`：**零改动**，换对 dev server 后即通过（`8 次内存命令，0 次真实业务访问`）。
- `scripts/ui-check-interactions.mjs` 两处：
  1. 采购菜单从「四项都要在」改成「三项在 + 反向断言」：`getByRole("menuitem", { name: "办理此工单" }).count() === 0`（采购不得出现办理入口）且「创建新工单」按钮可见（采购应能建单）。
  2. 只读办理段身份从「采购」改「摄影」；`enterUser(user)` **不传角色**——单角色账号下登录页不渲染 `RadioGroup`，`getByRole("radio")` 会直接超时。
- 前提条件（易踩）：脚本默认打 `http://127.0.0.1:1420/.mimosa/session-ui-20261108/index.html`（`scripts/ui-regression.mjs:73`），所以必须用 `.mimosa/session-ui-20261108/vite.config.mjs` 起 dev server；`npm run dev`（默认 `vite.config.ts`）起的是根路径，`/.mimosa/...` 一律 404。

结果：`ui-check-interactions` 全绿（`10/10/10/17/15 次内存命令，0 次真实业务访问`）、`ui-check-logtoggle` 全绿（8 次）。

**⑤ 本轮实测（T12 收口时全部重跑）**

| # | 命令 | exit | 结果 |
| --- | --- | --- | --- |
| 1 | `npm run typecheck` | 0 | 0 诊断 |
| 2 | `npm run lint` | 0 | 0 error / 0 warning / 0 info（T12 时 62 文件，现 64 文件） |
| 3 | `npm run build` | 0 | 8.40 s，13 chunk，主入口 66.94 kB，CSS 184.50 kB，无 500 kB 警告 |
| 4 | `ui-check-interactions.mjs` | 0 | 10/10/10/17/15 次内存命令，0 次真实业务访问 |
| 5 | `ui-check-logtoggle.mjs` | 0 | 8 次内存命令，0 次真实业务访问 |

T12 收尾时 Rust 侧零改动（`admin_order.rs` mtime 01:50、`commands.rs` 01:30 均为 T9 时刻），故当时未重跑 cargo 三件套。**T13/T14 之后已重跑**，结果见 §3.8 / §3.9。

### 3.8 T13 · 两个 god module 拆成 5 个子模块（不改行为）

`commands.rs` 2744 行把 43 个 `#[tauri::command]`、鉴权闸门、设置读写、导出、办理编排全塞在一起；`process.rs` 2075 行同理。目标是**纯物理拆分**：不改任何行为、不动任何面向用户的错误文案、不改判定顺序。

| 新模块 | 行数 | 从哪来 | 包含 |
| --- | --- | --- | --- |
| `commands/settings.rs` | 354 | `commands.rs` 843–1179 | 9 个 settings_* 命令 + 8 个参数结构 + `validate_notification_args` + `named_table` |
| `commands/maintenance.rs` | 747 | `commands.rs` 1197–1921 | 工单 CRUD、路径检查/删除、清理预览/执行、素材审核、视频扫描、权限检查（13 个命令） |
| `commands/flow.rs` | 365 | `commands.rs` 851–1197 | `process_context` / `process_order` + 四张白名单（`PROCESS_ROLE_NAMES` / `DELEGATE_ROLES` / `action_key_known` / `role_action_allowed`） |
| `commands/session.rs` | 258 | `commands.rs` 609–846 | `recent_logs` / `admin_login` / `resume_admin` / `admin_logout` / `log_facets` / `db_check` / `db_fix` / `log_page` |
| `process/review.rs` | 637 | `process.rs` 1205–1818 | 视频审核、视频后期审核、美工后期审批三整条链（9 个函数）+ `other_label` |

拆完：`commands.rs` **1119** 行、`process.rs` **1472** 行（原 2744 + 2075 = 4819 → 现 2591 + 子模块 2103 = 4694，净减 125 行重复 import）。`lib.rs` 的 `invoke_handler` 按模块改写成 `commands::settings::*`（9 个）/ `commands::maintenance::*`（14 个）/ `commands::flow::*`（2 个）/ `commands::session::*`（8 个），`order_feedback` 留在 `commands.rs`。

**关键做法**：按行切片而非字符串替换（`lines = read().split('\n')`，用段落注释行定位，`assert` 首尾特征后 `'\n'.join(lines[start:end])` 写出，原处留 3–4 行指针注释）。用 `s.replace(长中文块)` 会因编码/转义 `assert s.count(old)==1` 报 0，这条路不通。可见性按需放开（`pub(crate)`），**不用 `use super::*;`**（pedantic 的 `wildcard_imports` 会直接报）。`process.rs` 只 re-export 外部真用到的 9 个函数，`ArtReviewContext` / `ReviewContext` 不 re-export（否则 unused imports）。

**验证**：`check --all-targets` 0 error 0 warning（11.28 s）、`test --all-targets` **283 passed / 0 failed**（10 二进制）、`clippy pedantic` **0 warning**。`too_many_lines` 的 `#[allow]` 从 7 处降到 5 处（`commands.rs` / `process.rs` 不再需要），剩下的是 `admin_order.rs:165 migrate_paths`、`db.rs:800`、`files.rs:202`、`lib.rs:48 run`、`media_server.rs:171`。（T17 后前两处随文件搬家，路径变为 `admin_order/create.rs` 与 `db/health.rs`，见 §3.11。）

### 3.9 T14 · 质量门固化 + 真库集成测试

两件事：把 §六 的验证矩阵变成一条命令；把「集成测试需要真库才真跑」变成一个人人可复现的流程。

**① `scripts/verify.mjs`（`npm run verify`）**：串起 8 项门禁，任一步非零即整体失败，最后打印耗时汇总表。

| npm script | 覆盖 | 实测 |
| --- | --- | --- |
| `npm run verify` | 类型检查 + Biome + build + cargo check + clippy + cargo test，真库与 perf 跳过 | **6 项全绿，41.8 s** |
| `npm run verify:fast` | 只跑静态检查（typecheck / Biome / cargo check / clippy） | 4 项全绿，~26 s |
| `npm run verify:full` | `verify` + 真库集成测试 | **7 项全绿，~160 s** |
| `npm run test:db:it` | 只跑真库集成测试 | 96 s |

**② `scripts/it-db.mjs` + `scripts/it-seed.sql`（`npm run test:db:it`）**：

```
[it-db] 复用已解压的 mariadb-11.4.5-winx64
[it-db] 初始化 datadir
[it-db] 启动 MariaDB :3316
[it-db] 建库与账号完成
[it-db] 已执行 000_baseline_schema.sql / 001_audit_log.sql
[it-db] 补齐 logs.order_id（基线快照缺列）
[it-db] 已执行 002_status_history_and_version_lock.sql
[it-db] 跳过 003（002 已建同名触发器）
[it-db] 已执行 004_edit_product_path_field.sql
[it-db] 已执行 it-seed.sql
[it-db] 跑 cargo test --all-targets（WMS_DB_IT=1）
[it-db] 集成测试全部通过 ✅
```

| 项 | 做法 |
| --- | --- |
| 取数据库 | 便携版 MariaDB 11.4.5 Windows zip（~90 MB），首次下载缓存到 `desktop/.it-db/cache/`，解压到 `desktop/.it-db/`，已进 `.gitignore`。**不依赖 Docker**（本机 daemon 起不来）、**不依赖 WSL**（apt 全超时）、**不依赖本机 MySQL**（没装） |
| 起服务 | 随机固定端口 3316，`127.0.0.1` 绑定，`--skip-name-resolve`；`portOpen()` 轮询探活而非 `sleep`；`SIGINT` / 异常路径都会 `taskkill /T /F` 收尾 |
| 建库 | `DROP DATABASE IF EXISTS` + `CREATE DATABASE … utf8mb4/utf8mb4_unicode_ci`，建 `mcs_by_takuya`@`%` 账号并授权 |
| 迁移 | 依序跑 000→004；**002 之前必须补 `logs.order_id`**（见下方坑）；**003 跳过**（与 002 的触发器重复且无 `DELIMITER` 包裹，只能手跑） |
| 夹具 | `it-seed.sql` 幂等（先 DELETE 再 INSERT）：4 产线 / 7 角色 / 3 项目类型 / 3 项目内容 / 4 用户 / 1 版本 / 3 工单 / 4 日志 |
| 跑测试 | `cargo90.cmd test --all-targets -- --test-threads=1`，环境变量 `DB_SWITCH=db1 DB_HOST=127.0.0.1 DB_PORT=3316 WMS_DB_IT=1` |

实测结果（5 个集成测试在真库上真的跑了，不再是 skip）：

```
dashboard_it   23 passed   departments=4 orders=3 first=WO-2026-001 status=pending logs=2
db_check_it    24 passed   4 项 fix 全 applied=false（幂等成立），检查项全 [ok]
dict_it        23 passed   project_types=3 项 project_contents=3 项
logs_it        23 passed   all rows=4，7 个 key，user_name=张三 scoped=1 ghost=0
perf_it        23 passed   orders rows=3 in 14.829ms，scan-per-order 30.2µs vs bucket-by-id 32.1µs，identical=true
```

**这条路上踩到的三个真坑（都是仓库自身缺 OSS 记录导致的，已写进注释）**：

1. **基线 dump 缺 `logs.order_id`**。`migrations/000_baseline_schema.sql` 是生产库更早的快照，`mcs_by_takuya_logs` 只有 id/role/action/timestamp/ip_address/action_type/details/user_name；但 `db.rs:503/514/557/590/951` 与 `orders.rs:194` 全在读写 `order_id`，`002_status_history_and_version_lock.sql:53` 更直接在 `(order_id, timestamp)` 上建索引 —— 在纯基线库上跑 002 报 `ERROR 1072 (42000) at line 53: Key column 'order_id' doesn't exist in table`。**结论：生产库这列是应用曾经手工 ALTER 加上的，仓库里没有任何 DDL 记录它。** 脚本在跑 002 前用 `INFORMATION_SCHEMA` 判存再 `ALTER`，幂等补列。
2. **`004_edit_product_path_field.sql` 必须带库名执行**。它用 `SET @dbname = DATABASE()` + `PREPARE`，不带库名会报 `ERROR 1046 (3D000): No database selected`。
3. **`003_status_history_trigger.sql` 不能脚本化执行**。它的 `CREATE TRIGGER … BEGIN … END` 没有 `DELIMITER` 包裹（原文件注释写的是「Navicat 全选 → 运行」），且与 002 里的触发器完全重复。脚本里显式跳过。

另外两个工具坑：

4. **Node 在 Windows 不能直接 `spawnSync('.cmd')`** —— 抛 `EINVAL`，必须 `shell: true`；而 desktop 路径含 `+`，命令串里要自己加引号。
5. **`vite` 的 chokidar 会去 watch `desktop/.it-db/`**，撞上 Windows `EBUSY` 把 dev server 直接打挂（实测报 `EBUSY: resource busy or locked, watch '…\.it-db\cache\mariadb-11.4.5-winx64.zip'`）。`vite.config.ts` 的 `server.watch.ignored` 已加 `**/.it-db/**`。

**③ 顺手修掉一个会伪报绿灯的坑**：`scripts/clippy90.cmd` 原来是 `cargo-clippy.exe %*`，这个二进制**不透传 `-- -W …` 参数、也不认 `clippy` 子命令**，于是 `clippy90.cmd --all-targets -- -W clippy::pedantic` 会退化成裸 `cargo check` 并静默报 0 warning（实测 `Finished in 1.0s` 就是假象）。已改成 `cargo.exe clippy %*`。现在用它跑 `-W clippy::unwrap_used` 会如实报 108 条，跑 `-D clippy::pedantic` 才 0 error —— 这个对照才是 pedantic 真清零的证据。

### 3.10 T15 · 补上 CI 定义（`.github/workflows/desktop-verify.yml`）

**为什么单独一节**：§7.3 长期挂着「无 CI」这一条。本轮不擅自 `git init`（仓库当前不是 git repo，初始化提交策略应由仓库主人决定），但可以把**工作流定义本身**提前写好——`git init` + 推送到 GitHub 的当天它就会生效，不必再回头补。

文件：`.github/workflows/desktop-verify.yml`（仓库根目录，不在 `desktop/` 下，因为 GitHub 只认根级 `.github/`）。三个 job，全部 `runs-on: windows-latest`（这活儿在 Linux 上跑不了：`cargo90.cmd` 要 MSVC 环境、`it-db.mjs` 下的是 winx64 MariaDB、`perf-guard` 用 Chromium）：

| job | 触发 | 跑什么 | 做什么准备 |
| --- | --- | --- | --- |
| `static` | push / PR / 手动 / 定时 | `npm run verify:fast`（typecheck + Biome + cargo check + clippy pedantic） | rustup 装 1.90.0 + clippy、`Swatinem/rust-cache` 缓存 `src-tauri/target` |
| `full` | **仅**手动 + 每周一 18:00 UTC | `npm run verify:full`（再加 build + 全 target 测试 + 真库集成测试） | 同上 + `npx playwright install chromium`（不上 90 MB MariaDB 到每个 PR 头上） |
| `perf` | **仅**手动 | `npm run perf:guard`（`PERF_BROWSER=bundle`） | 起 dev server 并轮询探活 60 s |

**两个必须在 runner 上就地处理的仓库自身问题（都已写进 workflow 的步骤注释）**：

1. **`src-tauri/.cargo/config.toml` 的 `[build] rustc/rustdoc` 写死了本机绝对路径**（`C:\Users\14147\.rustup\toolchains\1.90.0-…\bin\rustc.exe`）。runner 上这个目录不存在。workflow 用一步 PowerShell 把这两行过滤掉——因为 `rust-toolchain.toml`（`channel = "1.90.0"`）加上 `rustup default 1.90.0` 已经能保证版本一致，本机那两行纯属为压制「PATH 上的 1.88 完整工具链」。**本地不要跟着删**，本地删了 `npm run tauri dev` 会退到 1.88。
2. **`scripts/cargo90.cmd` 依赖 `VCVARS` 环境变量**（默认值指本机的 `E:\VisualStudio\VC\Auxiliary\Build\vcvars64.bat`）。workflow 用 `vswhere.exe` 动态解析 VS 安装路径并写进 `$GITHUB_ENV`。runner 上 vswhere 一定有（GitHub 的 windows-latest 预装 VS 2022 Build Tools）。

其余细节：`concurrency` 按 ref 分组且 `cancel-in-progress: true`（连推多个 commit 只留最后一个）；路径过滤只对 `desktop/**` / `migrations/**` 生效（Python 旧应用改动不触发）；失败时 `upload-artifact` 收 `*.log` 与 `.it-db/**/*.err`。

**当前状态**：这张 YAML 已用 `yaml.safe_load` 校验通过（3 job / 25 step，`on` 展开为 push / pull_request / workflow_dispatch / schedule 四项）。它**尚未真正跑过**——没有 git repo 就没有 GitHub Actions。这一点在 §十 也如实记了一条。

### 3.11 T17 · 两个次级 god module 再拆（`db.rs` + `admin_order.rs`，不改行为）

T13 把 `commands.rs`（2744）与 `process.rs`（2075）切开之后，`db.rs` 1562 行与 `admin_order.rs` 992 行就成了仓库里最大的两个文件。T17 用**完全相同的手法**（按行切片、不改行为、不改文案）把它们也拆成按职责划分的目录。

| 原文件 | 行数 | 拆成 | 新文件（行数） | 合计 |
| --- | --- | --- | --- | --- |
| `admin_order.rs` | 992 | `admin_order/` | `mod.rs` 230 / `create.rs` 326 / `delete.rs` 135 / `clean.rs` 136 / `inspect.rs` 223 | 1050（+58 为 5 份 `//!` 文档与 import 头） |
| `db.rs` | 1562 | `db/` + 根 `db.rs` | 根 `db.rs` 164 / `users.rs` 267 / `logs.rs` 106 / `orders.rs` 232 / `health.rs` 524 / `settings.rs` 351 | 1644（+82 同上） |

**`admin_order/` 的职责划分**（五个文件各自的 `//!` 文档都写明了不变量）：

| 文件 | 包含 | 不变式（摘自文件头） |
| --- | --- | --- |
| `mod.rs` | 原模块级文档 + `mod clean/create/delete/inspect;` + 精确 `pub(crate) use` 列表 + `pub(crate) type Str` + **全部 14 个单测** | 对外表面只有 maintenance.rs 实际用到的 16 个条目，其余 `pub(super)` |
| `create.rs` | `OrderForm` / `create_order` / `migrate_paths` / `update_order` / `copy_dir_all` | 「目标已存在 → 跳过不覆盖；迁移失败 → 把已搬的搬回去再返回错误，库里一个字都不改」 |
| `delete.rs` | `DeletePreview` / `delete_preview` / `delete_order_paths` / `delete_order` | 「**逐条删**，任一路径删除失败就整体中止、工单记录保留」 |
| `clean.rs` | `CleanPreview` / `clean_preview` / `clean_video_source` / `walk_files` / `is_drp` / `prune_empty` | 「`.drp`（`DaVinci Resolve` 工程文件）必须原样保留」 |
| `inspect.rs` | `PathInspection` / `inspect_path` / `collected_flags` / `order_log_rows` / `inspect_paths` / `delete_checked_path` | 「查询日志与扫描磁盘被刻意拆成两步，好让扫描那一步整体进阻塞线程池」 |

**`db/` 的职责划分**：

| 文件 | 包含 | 说明 |
| --- | --- | --- |
| `db.rs`（根，164） | 新 `//!` 文档 + `mod`/`use` 声明 + `type Str` + `like_pattern` + `ORDER_COLUMNS` / `ORDER_JOINS` + `row_to_json` + `connect` + `audit` + 2 个单测 | 只留**跨模块共享件**：SQL 列拼接常量、行转 JSON、连通与审计 |
| `users.rs`（267） | `UserRecord` / `get_roles` / `get_departments` / `get_project_types` / `get_project_contents` / `get_project_type_contents_map` / `get_users` / `find_users` / `save_user` / `delete_user` / `NamedTable` / `add_named` / `remove_named` | 字典表与用户 CRUD |
| `logs.rs`（106） | `LogFilter` / `Page` / `LogPage` / `find_logs` / `get_action_types` / `get_user_names` | 日志查询与分页 |
| `orders.rs`（232） | `get_work_orders` / `get_work_order_by_id` / `get_recent_logs(_for)` / `PROGRESS_ACTIONS` / `get_logs_by_order_ids` / `get_order_logs` / `get_latest_version` / `version_gt` / `to_progress_input` | 工单查询与进度聚合 |
| `health.rs`（524） | `CheckItem` / `TableStat` / `DbCheckReport` / `check_database` / `FixKind` / `FIXABLE` / `FixOutcome` / `apply_fix` + 5 个 `information_schema` 探测助手 | 库体检与自愈（唯一还需要 `too_many_lines` allow 的新位置） |
| `settings.rs`（351） | `ReviewFeedback*` / `LineNotificationView` / `FeatureSettingsView` / 三张自建表的 `ensure_*` + 读写 + `mask_secret_hint` | 系统设置、审核反馈、通知配置 |

**四个只有真拆才会暴露的坑（全部实测确认，另有 4 条更一般化的已写进 §八 第 16–19 条）**：

1. **`db.rs` 被 5 个集成测试用 `#[path = "../src/db.rs"] mod db;` 整个拉进测试 crate**，所以子模块的 `mod` 声明**必须带 `#[path = "db/xxx.rs"]`**。写成裸 `mod health;` 会让 rustc 去 `tests/` 下找 → `error[E0583]: file not found for module health`（health / logs / settings / users 各报一条）。已用一次性探针验证这个写法在「lib 构建」与「测试 crate include」两种形态下都能解析。
2. **根模块的 `pub(crate) use xxx::*;` 在测试 crate 里会报 `unused_imports`**（每个 `*_it.rs` 3–4 条）。这些 re-export 是**对外的表面而非本 crate 自用**，属于预期，所以逐条加 `#[allow(unused_imports)]` 并写明理由。
3. **`like_pattern` 与 `column_exists` 的跨模块依赖必须显式提升**：`like_pattern` 原本写在 users 段，但 `logs.rs` 的 `find_logs` 也要用 → 提到根 `db.rs` 成 `pub(crate) fn`；`column_exists` 定义在 `health.rs` 却被 `orders.rs` 的 `get_work_order_by_id` 调用 → 放开成 `pub(crate)` 并 `use super::health::column_exists;`。
4. **原文件是 CRLF，按行切片会把 `\r` 带进新文件**（初版 `db/health.rs` 检出 517 行带 `\r`）。切片后统一 `s.replace('\r\n','\n').replace('\r','\n')` 重写，T17 新增的 11 个文件现在全部是行尾 0 个 CR。（仓库里 `config.rs` / `files.rs` / `local_ip.rs` / `main.rs` / `progress.rs` 仍是 CRLF——那是历史遗留，T17 未触碰。）

**验证**：`cargo check --all-targets` 0 error 0 warning（5.95 s）、`cargo clippy --all-targets -- -D clippy::pedantic` **0 warning**（12.64 s）、`cargo test --all-targets` **283 passed / 0 failed**（10 个二进制）。`spawn_blocking` 总数仍是 **20**，只是随拆分重新分布（`admin_order.rs` 的 2 处变成 `admin_order/create.rs` 1 + `admin_order/delete.rs` 1）。`too_many_lines` 的 `#[allow]` 仍是 **5 处**，其中 2 处随文件搬家换了位置（`db.rs:800` → `db/health.rs`、`admin_order.rs:165` → `admin_order/create.rs`），行号不再指向已不存在的路径。

**净效果**：本次拆的两个文件都不再是仓库里的大头 —— `admin_order.rs` 消失（最大碎片 326 行）、`db.rs` 从 1562 降到 164（最大碎片 `db/health.rs` 524 行）。

T17 之后仓库里 **>500 行的 Rust 文件仍有 6 个**（实测 `wc -l` 快照，不是全清零）：

| 文件 | 行数 | 备注 |
| --- | --- | --- |
| `src/process.rs` | **1472** | T13 后仍是最大单文件；审核链已切到 `process/review.rs`（637），剩下的是办理链主体 |
| `src/commands.rs` | **1119** | 还压着 ~14 个命令 + `mod tests` |
| `src/files.rs` | 833 | 未拆过；`too_many_lines` allow 在 `:202` |
| `src/commands/maintenance.rs` | 747 | T13 拆出来的（原 `commands.rs` 1197–1921 段） |
| `src/process/review.rs` | 637 | T13 拆出来的 |
| `src/db/health.rs` | 524 | T17 拆出来的（`check_database` + 5 个 `information_schema` 助手） |

其余 20 多个 `.rs` 都在 500 行以下。所以准确说法是：**最大单文件从 2744（T1 前）/ 1562（T13 后）降到 1472（T13 后 `process.rs` 未动）**——T17 并没有改变「最大单文件」这个数字，它消除的是 T13 之后**新增的两个次级大头**（1562 与 992）。

### 3.12 T18 · 办理链按角色族再拆 + `check_database` 分段（不改行为）

T17 之后仓库里最大的两个「可拆点」是 `process.rs`（1472 行，办理链主体 + 动作表 + 单测）和 `db/health.rs` 的 `check_database`（单函数 233 行，靠 `#[allow(clippy::too_many_lines)]` 压着）。T18 把这两处按**职责边界**（而不是按行数平均）切开。

| 原文件 | 行数 | 拆成 | 新文件（行数） | 合计 |
| --- | --- | --- | --- | --- |
| `process.rs` | 1472 | `process.rs`（根）+ `process/` | 根 **440** / `photo.rs` 267 / `ops.rs` 143 / `art.rs` 270 / `edit.rs` 309 / `actions.rs` 142 | 1571（+99 为 5 份 `//!` 文档与 import 头） |
| `db/health.rs` | 524 | 同文件内分段 | 根 **577**（`check_database` 从 233 行降到 ≈50 行，新增 9 个分段函数） | 577（+53） |

**`process/` 的职责划分**（切分线就是原文件里的五条 `// ----` 段落注释，不是人为凑数）：

| 文件 | 包含 | 为什么这样切 |
| --- | --- | --- |
| `process.rs`（根，440） | 模块文档 + `mod`/`pub use` 声明 + 9 个 `ROLE_*` 常量 + `role_matches` + `Actor` / `ActionTrace` / `ProcessOutcome` + 7 个共享私有助手 + 5 个状态写库助手 + **全部 10 个单测** | 这些是五段流程共同依赖的骨架；留在一处，子模块只 `use super::{...}` |
| `photo.rs`（267） | `POST_APPROVED` / `PhotoContext` / `photo_context` / `photo_upload` / `photo_distribute` | 采购只新建工单不参与办理链，所以这里只含摄影 |
| `ops.rs`（143） | `ops_add_product` / `ops_claim` / `sales_claim` | 运营与销售共用「领取素材」，且都不搬文件，只有状态推进 + 外部同步 |
| `art.rs`（270） | `ArtContext` / `art_context` / `art_claim` / `art_select_product` / `export_art_work` / `art_distribute` | 美工链：分发前按 `orders::blocked_dir_keywords` 查成品目录黑名单 |
| `edit.rs`（309） | `EditContext` / `edit_context` / `edit_claim` / `edit_select_product` / `edit_submit` / `edit_distribute` | 剪辑链，比美工多一步「提交后期审核」；`edit_context` 是**同步 fn**（只读内存字段，目录扫描由调用方塞进阻塞池） |
| `actions.rs`（142） | `AvailableAction` / `action` / `available_actions` | 纯映射「角色 × 上下文标志 → 动作列表」，不碰库也不碰盘；与办理链是正交关注点 |

根文件保留的共享助手：`ok` / `key_of` / `transfer_or_error` / `run_transfer` / `transfer_labelled` / `now_stamp` / `local_or_error`（无状态）+ `record` / `notify_department` / `set_status_synced` / `set_time_synced` / `set_local_fields`（写库）。

**`check_database` 的分段**（每一段一个函数，编排函数只剩顺序调用与汇总）：

| 函数 | 覆盖 | 备注 |
| --- | --- | --- |
| `check_required_tables` | 六张必需业务表是否存在 | `REQUIRED_TABLES` 从函数内 `const` 提到模块级 |
| `check_migrations` | 001 的审计表、004 的 `edit_product_path` 列 | 两项都可 `push_fixable` |
| `check_indexes` | `idx_logs_order_time` / `idx_logs_action_time` | 先取一次 `index_names` 再比对，避免每项各查一次 |
| `check_consistency` | 按表存在与否派发到下面三个 | 原逻辑是三个独立的 `if table_exists`，现在收口到一处 |
| `check_users` / `check_orders` / `check_logs` | IP 唯一、角色非空 / 产线孤儿 / `order_id` 为空计数 | 从 `check_consistency` 里拆出，单段可读 |
| `table_stats` | `information_schema.TABLES` 的规模快照 | `#[allow(clippy::cast_precision_loss)]` 只挂在这里（原挂在整函数上） |
| `flag_large_tables` | >5,000,000 行的容量提醒 | 纯判断 + push，同步 fn |
| `check_database` | 版本 / 字符集 / 排序规则 + 顺序调用上面 5 步 + 汇总计数 | **不再需要 `too_many_lines` allow** |

**踩到的坑（都只有真拆才暴露）**：

1. **切分时把 `pub use review::{` 的开头一起切掉了**（它正好落在 1–29 行的「头部」与 31 行起的「正文」之间），于是 `process.rs` 里剩下孤零零的 `art_post_approve, ...};` → `error: unexpected closing delimiter: }` 指向 `pub use photo::{...}` 那一行的花括号。修法：补回 `pub use review::{` 三行。教训是**按行切片前必须先确认切点落在条目边界上**，`pub use xxx::{` 这种跨行条目要把左花括号留在同侧。
2. **`use crate::db;` 在根文件里变多余**：`db::delete_review_feedback` 的唯一调用点在 photo 段。同类的还有 `use crate::paths::{self, OrderKey};` 里的 `self`（根文件只用 `OrderKey`）与 `process/art.rs` 里多写的 `local_or_error`（art 段没有 rollback 场景）。
3. **`PhotoContext` / `ArtContext` / `EditContext` 三个结构体没有任何外部代码按类型名引用**（`commands/flow.rs:161/189/195` 全部是 `let photo = process::photo_context(...)` 这种类型推导），所以它们不能进根的 `pub use`，否则 `unused import`。三个类型本身仍是 `pub`、仍随函数返回类型对外可见，只是不重新导出名字。
4. **`check_database` 里的 `#[allow(clippy::cast_precision_loss)]` 要跟着搬走**：它原来挂在整函数上，分段后浮点转换全部集中在 `table_stats`，allow 只能挂在那儿；留在 `check_database` 上会变成无效 allow（`clippy::allow_attributes_without_reason` 不会报，但 pedantic 下这是噪声）。
5. **`//!` 文档里的 `MySQL` 裸写会被 `clippy::doc_markdown` 卡**（`error: item in documentation is missing backticks` 指向 `db/health.rs:316`），同时「一行里既有 `5. 表规模。` 又有后文」会被判成 `doc list item without indentation`。修法：序号行独立成段，`MySQL` / `TABLE_ROWS` 全部加反引号。

**验证**：`cargo check --all-targets` 0 error 0 warning；`cargo clippy --all-targets -- -D clippy::pedantic` **0 warning**；`cargo test --all-targets` **283 passed / 0 failed**；`node scripts/verify.mjs` 6/6 通过；`node scripts/verify.mjs --with-db` 6/6 通过（真库集成测试 87.1 s）。

**净效果**：`process.rs` 1472 → 440（最大碎片 `edit.rs` 309），`commands.rs` 1119 成为仓库最大单文件；`too_many_lines` 的 `#[allow]` 从 **5 处降到 4 处**（剩 `files.rs:202`、`lib.rs:48`、`media_server.rs:171`、`admin_order/create.rs:158`），这是本轮唯一一个「实际消除了一条 lint 抑制」的收获。

### 3.13 T19 · 命令层与文件层按职责再拆（`commands.rs` 1119 / `files.rs` 833，不改行为）

T18 之后仓库最大的单文件是 `commands.rs`（1119 行）。它其实混了四类东西：**全局状态与方法**、**窗口首屏读模型**、
**无状态的壳命令**（打开目录 / 报表 / 版本闸门 / 前端日志）、以及**25 个单元测试**。
`files.rs`（833 行）混的是**盘点**、**搬运**、**退回**、**只读媒体清单**四件事。
T19 把两者都按职责切开，并顺手拆掉了 `transfer_with_progress` 身上那条 116 行的 `too_many_lines` 豁免。

| 原文件 | 行数 | 拆成 | 新文件（行数） | 合计 |
| --- | --- | --- | --- | --- |
| `commands.rs` | 1119 | `commands.rs`（根，只剩模块声明）+ `commands/` 4 个新文件 | 根 **28** / `state.rs` 253 / `board.rs` 289 / `shell.rs` 172 / `tests.rs` 403 | 1145（+26 是根文件的 7 条 `mod` 声明与一份分组文档；`session.rs` 同时 258 → 274，因为 `LoginVerdict` / `AdminAuth` 从父模块搬进了唯一使用它们的 `session`） |
| `files.rs` | 833 | `files.rs`（根）+ `files/` 4 个新文件 | 根 **353** / `transfer.rs` 241 / `media.rs` 182 / `reject.rs` 69 / `inventory.rs` 64 | 909（+76 是 5 份 `//!` 文档头与 import） |

**`commands/` 的职责划分**：

| 文件 | 包含 | 为什么这样切 |
| --- | --- | --- |
| `commands.rs`（根，28） | 一份分组 `//!` 文档 + 7 条 `mod` 声明 + `#[cfg(test)] mod tests;` + `pub use state::AppState;` | 拆完就只剩「这是个命令层」这一句事实；`AppState` 仍从 `commands::` 直接可见，`lib.rs` 与四个旧子模块的 import 路径一个都不用改 |
| `state.rs`（253） | `SESSION_SEQ` / `LocalUser` / `AppState` / 全部 14 个方法（`new` / 会话令牌 4 个 / `require_admin` / `require_pool` / `login_failures` / `resolve_actor` / `resolve_delegate` / `actor_for` / `ensure_order_in_scope` / `resolve_departments` / `local_user`） | 唯一有内部状态的东西；14 个方法全改成 `pub(super)`——它们只给同目录的四个命令族用，不该再往外漏 |
| `board.rs`（289） | `BootstrapInfo` / `OrderRow` / `OrderDetail` / `field_of` / `evidence_of` / `fallback_feedback_from_logs` / `bootstrap` / `OrderDictionaries` / `order_dictionaries` / `work_orders` / `work_order_detail` | 全部是**只读**读模型：一屏所需的启动载荷、工单列表、抽屉详情、下拉字典。与写操作混在一起时最难看清「这条命令会不会改数据」 |
| `shell.rs`（172） | `GateInfo` / `spawn_open_folder` / `open_order_raw_root` / `order_feedback` / `file_tasks` / `report_overview` / `nas_readonly_status` / `client_log` / `version_gate` | 无状态或只碰浏览器外壳的一批：开目录、任务面板轮询、报表、NAS 只读探活、前端日志、版本闸门。它们都不需要 `AppState` 之外的协作对象，也不进办理链 |
| `tests.rs`（403） | 原 `mod tests` 的 25 个 `#[test]` + `empty_state()` / `scan_item()` 两个 helper | 测试占了原文件 36%，是「文件看起来大」的主因之一。独立成文件后 `use` 全改显式（`use crate::commands::{flow, maintenance, session, settings, AppState};`），不再靠 `use super::*` 白拿一切 |

**`files/` 的职责划分**（这一层的切分线是「谁在搬东西、谁只读数」）：

| 文件 | 包含 | 为什么这样切 |
| --- | --- | --- |
| `files.rs`（根，353） | 安全规则文档 + 4 条 `#[path] mod` + 4 条 re-export + `JUNK_FILES` / `REJECT_DIR` / `Mode`+`impl` / `RelPath`+`impl` / `Inventory` / `relative_is_safe` / `TransferReport`+`impl` + **全部 9 个单测** | 这些是四个子模块共用的词汇表与不变式（尤其 `relative_is_safe`：所有搬运动作的前提），留在一处 |
| `files/inventory.rs`（64） | `inventory` / `filter_by_extension` | 盘点是所有搬运动作的**唯一入口**——`transfer` 与 `reject_files` 都只接受它产出的 `RelPath`，所以「路径不含 `..`」在源头就成立 |
| `files/transfer.rs`（241） | `stays_inside` / `is_equivalent` / `transfer` / **新增 `ItemOutcome` + `transfer_item`** / `transfer_with_progress` / `copy_tree` / `remove_path` / `prune_empty_dirs` / `is_empty_dir` | 真正的写盘动作。新增的 `transfer_item` 返回 `ItemOutcome::{Copied, Moved, Duplicate, Mismatch, Failed}`，把「一个文件该怎么处理」的全部分支收进去，`transfer_with_progress` 只剩校验 + 计数 + 回调，**`too_many_lines` 豁免因此可以删掉** |
| `files/reject.rs`（69） | `reject_files` | 退回是唯一会往 `不通过/` 里写、且**绝不覆盖**的动作（同名追加 `_1…_9999`）。它和普通搬运的冲突处理规则相反，放一起最容易改错 |
| `files/media.rs`（182） | `MediaFile` / `list_media` / `mime_of` / `resolve_preview_path` / `asset_url` | 只读数不写盘，且是**唯一对外暴露给 UI 的一层**（asset 协议流式播放）。`resolve_preview_path` 的 canonicalize + 白名单校验与搬运动作的安全规则也不是一回事 |

**踩到的坑（都是拆完才暴露的）**：

1. **`lib.rs` 不同步改路径会一次性炸 22 条 `E0433`**：`#[tauri::command]` 生成的 `__cmd__xxx` 与 `__tauri_command_name_xxx` 都挂在**原路径**上，所以 `commands::bootstrap` 变成 `commands::board::bootstrap` 之后，`invoke_handler` 里那 11 行的宏展开全断。改法是逐个替换到新路径，**注册总数仍 43 条**（这是每次拆分都该复核的硬指标）。
2. **`mod tests` 搬走时 `use super::*` 的隐含依赖会全部断掉**：原 `commands.rs` 的 25 个测试靠 `use super::*` 白拿了 `crate::process`、`crate::paths`、`crate::db`、`AppConfig`、`APP_VERSION`。搬到 `commands/tests.rs` 后只补了前三个，`crate::process` 漏了 → `E0433 failed to resolve: use of unresolved module or unlinked crate process` 共 11 条。教训：**搬测试模块时按报错逐个补 `use`，别指望一次写全**；反过来也说明 `use super::*` 会掩盖真实的依赖面。
3. **`files.rs` 的 re-export 在被 `#[path]` include 的测试 crate 里必然 `unused_imports`**：`tests/media_it.rs:14` 用 `#[path = "../src/files.rs"] mod files;` 把根文件拉进测试 crate，四个子模块各自被引入一次，于是 lib 与 lib-test 两侧各报一批。处理办法与 T17 相同——每条 `pub use` 上加 `#[allow(unused_imports)]` 并写明「这是对外表面」。
4. **`use std::path::PathBuf` 会跟着代码搬错位置**：`reject.rs` 拿到的是 `Path`，但切片时把父模块那行 `use std::path::{Component, Path, PathBuf};` 的形态照抄成了 `{Path, PathBuf}`，编译报 `warning: unused import: PathBuf`（lib 与 media_it 各一条）。
5. **CRLF 必须先归一化再切片**：`files.rs` 833 行全是 `\r\n`（它是 T5 之前就在的老文件），脚本第一行就 `TEXT.replace("\r\n", "\n")`，切出的 5 个文件 `grep -c $'\r$'` 全 0。若忘了这步，新文件会带着 CRLF 落地，而 `commands.rs` 恰好是 LF——一个目录里两种行尾。
6. **切分脚本自己的两个 bug**（都已修，记下来是因为同一个错犯过两次）：① `ROOT` 只算到 `desktop/` 而少了 `src-tauri`，首跑 `FileNotFoundError: E:\...\desktop\src\commands.rs`；② 先把 435–438 行的段落注释列成一个切片 PART，后来决定不单独成文件、删了 PART 却忘了删引用它的那一行，`KeyError: 'media_section'`。**切片脚本的 PART 表与拼装代码是两处，改一处必须同步另一处。**

**验证**：`cargo check --all-targets` 0 error 0 warning；`cargo clippy --all-targets -- -D clippy::pedantic` **0 warning**；`cargo test --all-targets` **283 passed / 0 failed**（10 个二进制）；`node scripts/verify.mjs` 6/6 通过；`node scripts/verify.mjs --with-db` 6/6 通过（真库集成测试 70.6 s，比 T18 的 87.1 s 快，因为 `desktop/.it-db` 的 datadir 已缓存）。

**净效果**：`commands.rs` 1119 → **28**，`files.rs` 833 → **353**；仓库最大单文件从 `commands.rs`（1119）变成 `commands/maintenance.rs`（**747**）——**首次出现「最大单文件 < 800 行」**。`#[allow(clippy::too_many_lines)]` 从 **4 处降到 3 处**（剩 `lib.rs:48 run`、`media_server.rs:171`、`admin_order/create.rs:158`），两轮（T18 + T19）合计把豁免从 5 处压到 3 处。
按 `wc -l` 复核，现在超过 400 行的文件共 11 个，全部 ≤ 747：`commands/maintenance.rs` 747 / `process/review.rs` 637 / `db/health.rs` 577 / `progress.rs` 492 / `reports.rs` 474 / `paths.rs` 468 / `video_scan.rs` 454 / `process.rs` 440 / `orders.rs` 436 / `media_server.rs` 427 / `commands/tests.rs` 403。全仓库 Rust 代码 **14000 行**（`src` + `tests`），5 组模块目录共 **28 个 `.rs`**、7764 行；`spawn_blocking` 总数仍 **20**（拆分只重新分布，没有新增也没有减少）。

### 3.14 T20 · 管理员运维与审核链按「风险面」再拆（`commands/maintenance.rs` 747 / `process/review.rs` 637，不改行为）

T19 之后仓库最大的单文件是 `commands/maintenance.rs`（747 行），它把**十三件事**装在一起：建单、编辑、删除、
路径检查、路径删除、清理预览、清理视频源、素材列举、素材预览、视频源扫描、扫描导出、权限盘查、以及它们共用的
15 个入参/出参结构体。`process/review.rs`（637 行）装的是三条后期审核链（视频审核 / 视频后期审核 / 美工后期审批）。

T20 的切分线不是「行数均匀」，而是**「一旦出错会损失什么」**：`maintenance` 按「写库并可能迁移目录」→
「会真删素材盘文件」→「只读」三档切，`review` 按阶段切（三阶段之间不共享任何私有状态）。

| 原文件 | 行数 | 拆成 | 新文件（行数） | 合计 |
| --- | --- | --- | --- | --- |
| `commands/maintenance.rs` | 747 | 根只剩模块声明 + `commands/maintenance/` 5 个新文件 | 根 **30** / `media.rs` 260 / `disk.rs` 195 / `create.rs` 163 / `scan.rs` 94 / `permission.rs` 74 | 816（+69 是 5 份 `//!` 文档头、6 份 import 清单与 5 条 `#[allow(unused_imports)]`） |
| `process/review.rs` | 637 | 根只剩模块声明 + `process/review/` 3 个新文件 | 根 **23** / `art_post.rs` 278 / `video.rs` 196 / `video_post.rs` 177 | 674（+37 同上） |

**`commands/maintenance/` 的职责划分**（切分线是「会不会动数据」）：

| 文件 | 包含 | 为什么这样切 |
| --- | --- | --- |
| `maintenance.rs`（根，30） | 一份分组说明 + 5 条 `#[path] mod` + 2 条真 re-export（`OrderIdArgs` / `AdminTokenArgs`）+ 3 条带 `#[allow(unused_imports)]` 的测试专用 re-export | 根文件只剩「这一层有五件事」这一句事实；`shell.rs` 要的 `OrderIdArgs`、`session.rs` 要的 `AdminTokenArgs` 路径一个都不用改 |
| `create.rs`（163） | `CREATE_ORDER_ROLES` / `CreateOrderArgs` / `CreateResult` / `order_create` / `EditOrderArgs` / `order_update` | **唯一会写库、且编辑可能触发整目录迁移**的一组。`order_update` 之前还挂着 `nas_policy::ensure_writable("编辑工单（可能迁移目录）")`，把它和「只读预览」放一起最难看清风险 |
| `disk.rs`（195） | `OrderIdArgs` / `load_key` / `order_delete_preview` / `order_delete` / `order_path_check` / `DeletePathArgs` / `order_path_delete` / `order_clean_preview` / `CleanArgs` / `order_clean_video` | **六条命令全都会真删素材盘文件**（`load_key` 是它们共用的「工单 → 路径键」入口）。这三档里它最危险，所以单独成文件——`commands/maintenance/` 全层 **10 处 `spawn_blocking`** 里有 **5 处**在它这里 |
| `media.rs`（260） | `AdminTokenArgs` / `ReviewFilesArgs` / `ReviewFiles` / `review_media_files` / `PreviewFileArgs` / `PreviewFile` / `preview_media_file` / `review_roots` / `normalize_nas_path` | 只读，且 `review_roots` 的**环节白名单**是这一组的核心不变式——前端只能给「工单 + 环节 + 相对路径」，根目录一律由后端推导。白名单和它的两个消费者放一起，改动时不会被别的命令带偏 |
| `scan.rs`（94） | `video_scan_sources` / `ScanExportArgs` / `ScanExportResult` / `export_scan_report` / `write_scan_report` / `video_scan_export` | 02视频部源目录扫描与导出，只往用户选的目录写文件、从不删素材 |
| `permission.rs`（74） | `PermissionArgs` / `PermissionReport` / `path_permission_check` | 纯探测（读角色/部门目录模板 + 逐项 read_dir），与工单数据无关 |

**`process/review/` 的职责划分**（三阶段之间零共享，只共用 `process.rs` 的骨架助手）：

| 文件 | 包含 | 为什么这样切 |
| --- | --- | --- |
| `review.rs`（根，23） | 5 行说明 + 3 条 `#[path] mod` + 9 条函数 re-export + `other_label`（测试用） | 与 `process.rs` 的 `pub use review::{…9 项…}` 逐条对应，`process.rs` 一个字都不用改 |
| `video.rs`（196） | `ReviewContext` / `video_review_context` / `video_review_approve` / `video_review_reject` | 初审：要扫**全部 8 个摄影师**的上传目录，`reject` 还要逐目录搬进 `不通过/` |
| `video_post.rs`（177） | `video_post_review_context` / `video_post_approve` / `video_post_reject` | 后期审核：只看 `edit_product_path` 这一个目录，退回时按 `VID_EXTS` 过滤。直接复用 `video::ReviewContext`（两者返回类型完全相同） |
| `art_post.rs`（278） | `ArtReviewContext` / `art_post_review_context` / `art_post_approve` / `other_label` / `art_post_reject` | 美工后期审批：运营 / 销售**两侧各自审批**，通过时还要 `run_transfer` 分发到目标目录、两侧都齐才置「美工已完成」。它是三者里唯一会搬文件、也是唯一有 `other_label` 这种「另一侧」概念的 |

**踩到的坑（都是拆完才暴露的）**：

1. **`pub(super) use` 把可见性更窄的条目再往外导，会同时报 `E0364` 与 `E0603`**：`other_label` 原本是 `pub(super) fn`（只在 `review` 内可见），根文件写了 `pub(super) use art_post::other_label;`，而 `process.rs` 的单测要按 `review::other_label(...)` 调它。编译器先报 `error[E0364]: other_label is private, and cannot be re-exported`，再报两处 `E0603 function import other_label is private`。**修法是把两层的可见性一起放宽到 `pub(crate)`**，不是只改一层——re-export 语句的可见性不能超过被导出条目本身。

2. **Python 的 `Path.write_text()` 在 Windows 上会把 `\n` 翻成 `\r\n`**（见 §3.14 坑 2）。切片脚本用它落地，8 个新文件一次性全变 CRLF——而 `cat -A` 看不出差异、`cargo` 也不报错，只有 `grep -c $'\r'` 或 `read_bytes().count(b"\r")` 能发现。实测对照：`write_bytes(b"a\nb\n")` 读回 `b"a\nb\n"`（不变），`write_text("a\nb\n", encoding="utf-8")` 读回 `b"a\r\nb\r\n"`（被翻译）。**规则：写源码文件一律 `Path.write_bytes(s.encode("utf-8"))`**，或在写完后统一 `replace(b"\r\n", b"\n")` 再验 `CR=0`。顺带纠正一条旧结论：本仓库的行尾**并不统一**（`config.rs` / `local_ip.rs` / `progress.rs` / `main.rs` 仍是历史 CRLF），所以「新文件照抄邻居」也不安全，只能逐文件验。

3. **照抄父模块 import 会带进多余项**：`permission.rs` 抄了 `use super::media::AdminTokenArgs;`（实际只有 `scan.rs` 用它），`video_post.rs` 抄了 `use serde::Serialize;`（它只 import `video::ReviewContext`，自己不定义序列化结构体），两处都报 `warning: unused import`。**按「这个文件实际用到什么」重写 import，比整段复制父模块的头更省事。**

4. **命令注册路径现在是三层**：`commands::maintenance::order_delete` → `commands::maintenance::disk::order_delete`。13 条注册一次全改（`create` 2 / `disk` 6 / `media` 2 / `scan` 2 / `permission` 1），登记总数仍 **43 条**。这验证了 §八 第 24 条的判据在第二层嵌套上同样成立：**只要把 `invoke_handler` 里的路径指到「定义命令的那个模块」，宏生成的 `__cmd__*` 与 `__tauri_command_name_*` 就都能解析**；写错则是每条命令 2 条 `E0433`。

**验证**：`cargo check --all-targets` 0 error 0 warning；`cargo clippy --all-targets -- -D clippy::pedantic` **0 warning**；`cargo test --all-targets` **283 passed / 0 failed**（10 个二进制）；`node scripts/verify.mjs` 6/6；`node scripts/verify.mjs --with-db` 6/6（真库集成测试 **50.7 s**，比 T19 的 70.6 s 更快——datadir 与二进制都已缓存）。

**净效果**：`commands/maintenance.rs` 747 → **30**，`process/review.rs` 637 → **23**；仓库最大单文件从 `commands/maintenance.rs`（747）变成 `db/health.rs`（**577**）——**首次出现「最大单文件 < 600 行」**。`#[allow(clippy::too_many_lines)]` 仍是 **3 处**（`lib.rs:48 run`、`media_server.rs:171`、`admin_order/create.rs:158`），本轮**没有新增任何豁免**，也没有消除——这三处剩下的豁免都不是「文件大」，而是「单个函数一口气初始化整个 Tauri Builder 链」和「单个函数要覆盖几十个预览分支」，靠切文件解决不了。
按 `wc -l` 复核，T20 时超过 400 行的文件是 **9 个**（全部 ≤ 577）；T22 补了测试后 `db/health.rs` 577 → **635**、`files/transfer.rs` 241 → **421**，**>400 行的文件重新变成 10 个**：`db/health.rs` **635**、`media_server.rs` 513、`progress.rs` 492、`reports.rs` 474、`paths.rs` 468、`video_scan.rs` 454、`process.rs` 440、`orders.rs` 436、`files/transfer.rs` **421**、`commands/tests.rs` 403。T20 当时的清单是：`db/health.rs` 577 / `progress.rs` 492 / `reports.rs` 474 / `paths.rs` 468 / `video_scan.rs` 454 / `process.rs` 440 / `orders.rs` 436 / `media_server.rs` 427 / `commands/tests.rs` 403。全仓库 Rust 代码 **14106 行**（`src` + `tests`，63 个文件），7 组模块目录共 **36 个 `.rs`**（含 6 个根文件）、7870 行；`spawn_blocking` 总数仍 **20**。

### 3.15 T21 · 三处超长函数抽私有 fn（`too_many_lines` 减免清零）

T20 之后还剩 3 条 `#[allow(clippy::too_many_lines)]`，它们都不是「文件大」而是「单个函数长」，
拆文件解决不了，只能在函数内部找天然边界。三处都不新增行为、不改任何文案。

| 原函数 | 原行数 | 抽出的私有件 | 改后 | 依据的天然边界 |
| --- | --- | --- | --- | --- |
| `lib.rs` `run` | 116 | `fn setup_app(app: &mut tauri::App)` 47 行 | **73** | `run` 本来只有两件事：拼插件、注册命令；中间那段 `setup` 闭包（读配置 → 装只读策略 → 起媒体服务器 → 建连接池 → `app.manage` → 绑事件通道）与前后两者无关 |
| `media_server.rs` `handle_connection` | 141 | `read_request_head` 19 / `struct RequestHead` + `parse` 21 / `enum HeadOutcome` / `resolve_range` 19 / `enum RangeOutcome` / `write_unsatisfiable` 10 / `write_response_head` 22 / `stream_body` 22 | **73** | 一条 HTTP 请求天然是五段：读头 → 解析请求行与 `Range` → 查 token 并开文件 → 定状态码与字节区间 → 写头 + 流式发体 |
| `admin_order/create.rs` `migrate_paths` | 87 | `move_path` 14 / `rollback_moves` 5 / `product_pair` 22 | **47** | 迁移是「算清单 → 逐个搬 → 失败整体回滚」，其中「搬一个」（含跨卷退化）与「把成品目录那条路径并进清单」是两个独立小步骤 |

净效果：**`grep -rc "allow(clippy::too_many_lines)" src/` 从 3 处处处归零**，`src/` 里两处 `// 待拆分，见 OPTIMIZATION.md`
标记（`lib.rs:47`、`media_server.rs:170`）也一并删掉——它们指的对象已经不存在了，留着只会误导。

新增 8 个小函数 + 2 个枚举，**新增 0 个文件、新增 0 个测试**。行数净变化：`lib.rs` 164 → **175**（+11，多了一份 `setup_app` 的文档头与三行 `setup` 适配闭包）、`media_server.rs` 427 → **513**（+86，其中 47 行是 6 个函数的签名与文档、约 40 行是把内联代码包进函数体的开销）、`admin_order/create.rs` 326 → **338**（+12）。全仓库 Rust 14106 → **14215**（+109）。

验证：`cargo check --all-targets` 0 warning、`clippy -- -D clippy::pedantic` **0 warning**、`cargo test --all-targets` 仍 **283 passed / 0 failed**、`npm run verify` 6/6、`--with-db` 6/6（真库 85.9 s）、`--fast` 4/4。

**这一轮唯一的行为风险点在 `media_server.rs`**：`handle_connection` 是流式发视频的唯一路径，拆成 6 段之后「读头 → 写头 → 发体」的顺序、`HEAD` 提前返回、`content_len == 0` 提前返回、416 分支都换了写法（原来是两层 `match`，现在是 `match resolve_range(...) { Serve{..} => .., Unsatisfiable => .. }`）。它由 `media_server.rs` 里两个单测覆盖：`parses_standard_open_and_suffix_ranges`（7 个断言，纯函数）与 `streams_full_and_partial_range_responses`（真起 `127.0.0.1:0` 服务器，发真请求，比对 200 / 206 / 416 三种响应体）。这两个测试在拆分前后都绿，是这一轮唯一「有断言托底」的重写；另外两处（`run` / `migrate_paths`）是纯搬移。



### 3.16 T22 · 补白盒单测（lib 122 → 145，全量 283 → 335）

T21 的结论是「拆文件」与「抽私有 fn」两个手段都已用尽，再往下只能靠加测试或改架构。T22 挑了三个
**纯逻辑、不碰真实盘也不碰数据库就能测**的空白点，全部用临时目录或字符串构造，跑完即删。

| 目标 | 被测件 | 新增 | 覆盖的分支 |
| --- | --- | --- | --- |
| `src/db/health.rs`（原本 **0 个测试**） | `FixKind::parse` / `key` / `label` + `FIXABLE` | **4** | 四个固定 key 必须能反解；13 个非法输入（空串、大小写变体、首尾空格、前缀缺后缀、`drop table`、`audit_table;DROP`、`../audit_table`）必须一律拒绝；四个 key 非空、互不重复且顺序稳定（前端按此顺序渲染修复按钮）；`parse(key()).key() == key()` 往返一致 |
| `src/admin_order/create.rs` 的三个 T21 新助手 | `move_path` / `rollback_moves` / `product_pair` | **10** | 目标父目录不存在时自建；单文件也能搬（迁移清单里会出现成品文件，不只是目录）；源不存在报 `NotFound` 且不留目标；回滚按逆序搬回、回滚自身失败被吞掉；成品路径无值 / 不含旧叶子 / 叶子未变 → 都不产生迁移项；同一条 `from` 只入列一次；`product_pair` 给出的 `(from, to)` 真搬一次再回滚能原样复原 |
| `src/files/transfer.rs` 的 `ItemOutcome` | `transfer_item` 五个分支 + `is_equivalent` / `stays_inside` | **9** | `Copied` / `Moved` / `Duplicate` / `Mismatch` / `Failed` 逐条断言；复制模式允许覆盖、移动模式绝不覆盖且源与目标都原样保留；5 种非法相对路径（`../escape.jpg`、`..\\escape.jpg`、空串、纯空格、`C:/abs.jpg`）全部拒绝；不存在的源报「源文件不存在」并带上文件名；同大小等价 / 大小不同不等价 / 文件与目录不等价；`stays_inside` 接受自身与「尚不存在的子路径」（沿父级判定）、拒绝兄弟目录与不存在的基准 |

为了让 `admin_order/mod.rs` 的 `mod tests` 能直接调用，`create.rs` 里三个 T21 新助手从 `fn` 放宽成 `pub(super) fn`
（`migrate_paths` 与 `copy_dir_all` 原本就是 `pub(super)`）。**改 4 个文件、新增 0 个文件、新增 23 个 `#[test]`、新增 0 个 `#[allow]`。**

**「335」这个数字要看清楚**：真正新增的断言单元是 **23** 个（lib 侧 145 = 122 + 23）。335 之所以更大，是因为
`db/health.rs` 与 `files/transfer.rs` 被 6 个集成测试用 `#[path = "../src/..."]` 整文件 include：
`dashboard_it` / `db_check_it` / `dict_it` / `logs_it` / `perf_it` 各被带进 `health` 的 4 个（23/24/23/23/23 → 27/28/27/27/27），
`media_it` 被带进 `transfer` 的 9 个（23 → 32），合计 +29。**同一份断言在 6 个二进制里各跑一遍，覆盖率并没有翻 6 倍。**

验证（全部实测 exit 0）：`cargo check --all-targets` 0 error 0 warning、`cargo clippy --all-targets -- -D clippy::pedantic`
**0 warning**、`cargo test --all-targets -- --test-threads=1` **335 passed / 0 failed**、`npm run verify` 6/6、
`npm run verify:full` 6/6（真库 50.9 s）、`npm run verify --fast` 4/4。

### 3.17 T23 · 素材盘根可配置 + 把破坏性链路端到端真跑一遍

T22 收尾时留下的话是「真正危险的那一层只能等首次上线前的验收工单」。用户随后给了绿灯，同时划了一条硬线：
**可以给测试工单，但不能往真实素材盘 `\\dabadoc` 写一个字节，盘根要能换到别的目录。** 于是这一轮分两步。

#### 第一步：把写死的盘根变成运行时可配置

原来 `src/paths.rs:8-12` 是 `#[cfg(windows)] pub const VOLUMES: &str = r"\\dabadoc";`，全仓库 13 处直接拿它拼路径。
改成：

| 新增/替换 | 位置 | 说明 |
| --- | --- | --- |
| `pub const DEFAULT_VOLUMES` | `src/paths.rs` | 保留原来的 `#[cfg]` 两版默认值，语义不变 |
| `static VOLUME_ROOT: OnceLock<PathBuf>` + `pub fn volumes() -> &'static Path` | `src/paths.rs` | 读环境变量 `WMS_VOLUMES`，`trim()` 后为空则回落 `DEFAULT_VOLUMES`；首次调用后缓存 |
| `pub fn volumes_str() -> String` | `src/paths.rs` | 给需要 `String` 的地方（`permissions.rs` 的「共享盘根」条目、`normalize_nas_path` 的 `format!`） |
| `const RAW_LEAF / ART_LEAF / VIDEO_LEAF / CENTER_LEAF` + `fn sub_share(leaf) -> String` + `fn probe_roots() -> [String; 4]` | `src/permissions.rs` | 原来是 4 个写死 `\\dabadoc\\...` 的 `const`（各带 `#[cfg]` 两版），现在只留叶子段，根由 `volumes()` 拼 |

跟改的调用点共 13 处：`paths.rs:52`（`OrderKey::join`）、`paths.rs:204`（`edit_source_dirs`）、`permissions.rs:60`（`fn join`）、`:101`（「采购」的「共享盘根」条目）、`:194`（目标路径等于盘根时的特判）、`video_scan.rs:21` / `:26`（`video_root` / `raw_base`）、`commands/shell.rs:63`（`open_order_raw_root`）、`commands/maintenance/media.rs:241` / `:254`（`normalize_nas_path` 的两个 `format!`），外加 `tests/media_it.rs:24`（唯一在测试里引用该常量的地方）。

**不设 `WMS_VOLUMES` 时，拼出来的每一条路径与改动前逐字节相同**——这是这一步唯一需要保证的性质，也是它敢和后面的破坏性测试放在同一轮的原因。

#### 第二步：临时盘根 + 临时库，把整条链跑完

新增 `desktop/src-tauri/tests/accept_it.rs`（343 行，3 个用例 + 7 个 helper），用 `#[path]` include 了 `admin_order/mod.rs`、`config.rs`、`db.rs`、`orders.rs`、`paths.rs`、`permissions.rs`、`video_scan.rs`、`progress.rs`。

| 用例 | 做的事 | 实测输出 |
| --- | --- | --- |
| `acceptance_lifecycle_runs_against_temporary_volume` | 建单 → 在 24 条模板路径上各造一份素材（含 `不通过/bad.jpg` 与两个 `edit_source_roots` 的 `.drp` / `mp4`）→ 路径检查 → 改工单名触发整目录迁移 → 清理视频源预览 → 清理视频源 → 删除整单 | `[1] 建单 OK：AC-9001` / `[2] 造素材 OK：24 条模板路径` / `[3] 路径检查 OK：24/24 存在` / `[4] 改名迁移 OK：独立根目录 20 条已搬，4 条嵌套路径随父目录带走，旧路径全清空` / `[5a] 清理预览：待删 8 个 / 38 字节，保留 .drp 2 个` / `[5b] 清理视频源 OK：删 8 个，留 .drp 2` / `[6] 删除工单 OK：删 20 条路径，库记录已清` / `[7] 临时盘根已清理` |
| `move_path_falls_back_to_copy_across_volumes` | 源放 `std::env::temp_dir()`（`C:`）、目标放 `desktop/.accept-vol`（`E:`），先断言两个盘符不同，再真搬一个目录 | `[x] 跨卷回退 OK："C:" → "E:"，复制后删源` —— **T19 起就存在、从没被任何测试执行过的那条回退分支，第一次真跑** |
| `permission_and_scan_follow_configured_root` | 权限盘查的 `expand_targets` / `check_all` 与视频扫描的 `video_root`，全部只读 | `[y] 权限探测 OK：21 项目标全在配置盘根下`、`[z] 视频扫描 OK：root = E:\\...\\.accept-vol\\02图像部\\02视频部` |

**两道闸，不是一道**：`enabled()` 要求 `WMS_DB_IT == "1" && WMS_ACCEPT == "1"`。只看前者会出事——普通的
`npm run verify:full` 也带 `WMS_DB_IT=1`，但 `WMS_VOLUMES` 仍是默认的 `\\dabadoc`，那样就会撞到 `accept_root()` 的硬校验上；
而如果那道校验哪天失效，后果是**真的去删客户素材**。`accept_root()` 本身也挡着：盘根字符串不得含 `dabadoc`、
不得以 `/volumes` 开头、必须是绝对路径，否则直接 panic 并提示 `node scripts/it-db.mjs --accept`。

`desktop/scripts/it-db.mjs`（290 → 319 行）新增 `--accept` 模式：把它自己下载的便携 MariaDB 照常起在 `127.0.0.1:3316`，
额外把 `WMS_VOLUMES` 指到 `desktop/.accept-vol`、`WMS_ACCEPT=1`，并把 `cargo test --all-targets` 换成
`cargo test --test accept_it -- --test-threads=1 --nocapture`；开跑前先 `rm -rf` 那个目录，避免上一轮残留让断言假通过。

#### 第三步：验收跑出来的两个「不是 bug 的 bug」

1. **迁移只报 20 条，不是 24 条**。24 条模板路径里有 4 条是**另一条的子目录**（美工待审批的 `01运营/不通过`、`02销售/不通过`，剪辑待审核的 `不通过`，剪辑领取存放里的 `源文件`）。父目录先被整体搬走，轮到它们自己时 `from.exists()` 已是 false，被静默 `continue`。文件一个没少，所以断言改成「独立根 20 条 + 另加一条不变式：24 条新路径全部存在」。
2. **删除整单失败，报 `os error 3`**——这个是**真缺陷**，见 §4.11。

验证（全部实测 exit 0）：`cargo check --all-targets` 0 error 0 warning、`clippy --all-targets -- -D clippy::pedantic` **0 warning**、
`cargo test --all-targets -- --test-threads=1` **11 个二进制 402 passed / 0 failed**（145 + 0 + 67 + 27 + 28 + 27 + 27 + 32 + 27 + 10 + 12）、
`npm run verify` 6/6（33.2 s，其中 cargo test 因多一个二进制涨到 33.2 s）、`npm run verify --with-db` 6/6、
`node scripts/it-db.mjs --accept` → `test result: ok. 67 passed` + `[it-db] 验收工单全部通过 ✅`。
**不带 `WMS_ACCEPT` 时三个验收用例打印「跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）」并 ok**，
证明两道闸都真的生效（这条也实测过）。

### 3.18 T24 · 盘根离线预检 + 并发删除幂等 + 规模验收

T23 结尾如实列了四类未覆盖场景：并发删除、网络盘断连、单目录上万文件、>260 字符长路径。T24 先逐条给结论，再把能测的测掉。

#### 第一步：长路径——实测「不是问题」，不写代码

Windows 的 MAX_PATH 只在该进程没有 `longPathAware` 清单、且 API 没拿到 `\\?\` 前缀时生效。
Rust std 的 Windows 后端在 `std::fs` 入口内部走 `maybe_verbatim`，会给绝对路径自动补
`\\?\` / `\\?\UNC\`。用一个临时探针（已删除）在 **452 字符**深的临时目录上验证：
`create_dir_all` / `write` / `metadata` / `read_dir` 全部成功。因此本项目所有走 `std::fs` 的
扫描、复制、删除天然支持长路径，**不为它引入 `wide()` 之类包装**——那会是一次没有收益的
全仓库改动。真正还没验证的是 WebView 与 asset 协议对超长 URL 的处理，不在本轮范围。

#### 第二步：盘根离线预检（本轮唯一新增的「用户可见拒绝」）

旧行为在盘根整体离线时有两个静默错误：

- **删除工单**：`delete_preview` 的 24 条路径全部 `exists=false` → `delete_order_paths`
  把它们全记进 `missing`、返回 `Ok` → 异步侧继续 `DELETE` 数据库行 → **库已删、盘还在**；
- **编辑工单**：`migrate_paths` 看到旧目录全不存在 → 全部 `continue` → `UPDATE` 成功 →
  **库已改名、目录没搬**。

新增 `permissions::volumes_reachable()` 与 `require_volumes(action)`：自定义盘根（`WMS_VOLUMES`）
看自身是否可列目录；默认 `\\dabadoc` 是服务器根、`exists()` 恒失败，改探四个真实子共享。
预检放在**已经要进阻塞线程池的位置**（删除是同一个 `spawn_blocking` 的第一行、编辑是迁移线程的
第一行），不额外占用 tokio worker。接入四类动作：

| 动作 | 落点 | 离线时 |
| --- | --- | --- |
| 删除工单 | `admin_order::delete_order` 的 `spawn_blocking` 内 | 返回「素材盘不可达…删除工单已取消」，**不碰盘、不删库** |
| 编辑工单（改名迁移） | `admin_order::update_order` 的迁移线程内 | 返回「…编辑工单（目录迁移）已取消」，库不变 |
| 清理视频源 | `commands/maintenance/disk.rs::order_clean_video` | 拒绝执行，不再假报「清理 0 个」 |
| 删除单个检查路径 | 同文件 `order_path_delete` | 拒绝执行，不再误报「路径不存在」 |

盘在线但工单目录确实为空（新单还没拍摄）时，预检通过、流程照旧——预检只区分「盘不可达」，
不改变「目录为空」的正常语义。

#### 第三步：并发删除的幂等与回滚

1. `delete_order_paths` 的删除错误里 `NotFound` 归入 `missing`（对方已删/正在删），不再整体中止。
2. 只有 `NotFound` 还不够：Windows 上两个线程同时 `remove_dir_all` 同一个目录，落败方拿到的是
   **「拒绝访问 (os error 5)」**，不是「不存在」。新增 `remove_target`：`PermissionDenied` 时
   100 ms × 最多 20 次重试，每次重试前复查 `exists()`，对方删完就归入 `missing`；真权限错误在
   重试耗尽后原样返回。
3. `update_order` 的 `MigrationOutcome` 增加内部的 `moved` 对（不序列化）。数据库 `UPDATE`
   影响 0 行（并发删除）或 SQL 报错时，用 `rollback_migration` 把本次已搬目录按逆序搬回去，
   避免「目录已改名、库记录已不存在」的孤儿目录。

#### 第四步：验收扩容

`tests/accept_it.rs` 新增 `seed_scale`：挂在第一条模板路径下的 **2000 文件平铺目录** +
**30 层、>260 字符的深路径**，随建单 → 迁移 → 删除整链走；`inspect_paths` 与 `paths::scan_stock`
都断言至少看到 2001 个文件，迁移后深路径文件仍在且可读。另加两个用例：

| 用例 | 断言 |
| --- | --- |
| `delete_paths_stay_idempotent_when_two_admins_race` | 双线程同时删同一单：两方都不失败、各自覆盖 24 条；第三次调用 OK 且 24 条全 `missing` |
| `destructive_actions_refuse_when_volume_offline` | 盘根不存在时：删除返回「素材盘不可达」且库记录保留；编辑同样被拒且库里名称不变 |

#### 验证（全部实测 exit 0）

- `cargo check --all-targets` 0 error 0 warning；`clippy --all-targets -- -D clippy::pedantic` **0**；
- `cargo test --lib` **145 passed**；`cargo test --all-targets` **404 passed / 0 failed**
  （145 lib + 0 main + **69 accept_it** + 27 dashboard + 28 db_check + 27 dict + 27 logs + 32 media
  + 27 perf + 10 report + 12 video_scan）；
- `node scripts/it-db.mjs --accept` → `test result: ok. 69 passed`（首跑并发用例失败 11 条，
  重试助手落地后转绿，见 §4.12）；
- `npm run verify` **6/6**（含 typecheck / Biome / build / cargo check / clippy / 全量测试）。

改动文件 6 个：`src-tauri/src/permissions.rs`、`src-tauri/src/admin_order/{delete,create,mod}.rs`、
`src-tauri/src/commands/maintenance/disk.rs`、`src-tauri/tests/accept_it.rs`。**无前端改动、无 API 契约变更**；
新增的只有拒绝文案与 `MigrationOutcome.moved`（模块内部字段）。

### 3.19 T25 · 前端 UI 回归基线：19 个脚本首跑，1 个真布局问题 + 5 处脚手架过期

T24 之前的所有验证都停在「编译 / 单测 / 打包」，`scripts/ui-check-*.mjs` 自 T11 修过两个脚本后没有全量复跑。
T25 用 `.mimosa/session-ui-20261108` 的离线 dev server（`npx vite --config .mimosa/session-ui-20261108/vite.config.mjs`，
不连库、不碰盘）把 19 个 UI 脚本 + 性能守门完整跑了一遍。

#### 首跑结果

| 结果 | 脚本 |
| --- | --- |
| ✅ 直接通过（12） | `ui-check` / `ui-check-login` / `ui-check-admin-login` / `ui-check-approval` / `ui-check-editor` / `ui-check-filterbar` / `ui-check-modal-footer` / `ui-check-logcollapsed` / `ui-check-lograil` / `ui-check-sizes` / `ui-check-videoscan` / `ui-audit-layout` |
| ✅ 严格回归（3） | `ui-check-interactions` / `ui-check-logtoggle` / `ui-check-widths` |
| ⚠️ 首跑失败（4） | `ui-check-widths`（两个断言）/ `ui-check-admin`（编辑器不出现）/ `ui-check-process`、`ui-check-pathdisplay`（找不到「办理」）/ `ui-check-process-roles`（找不到「办理角色」） |
| ✅ 性能守门 | `TIME_TO_FIRST_ROW_MS 1324`、`ROW_NODES 30`、`TOTAL_NODES 963`，全达标 |

#### 唯一的真布局问题：名称列正文只有 124px

`ui-check-widths` 的约定是「名称列正文 ≥180px」。首跑在 1100×700 下量到 **124px**：
表格 `min-w-[1000px]` 减去 ID 116 + 产线 112 + 型号 120 + 发起人 62 + 需求人 62 + 两个进度列 192×2 = 856，
名称列只剩 144px，去掉 20px 内边距就是 124px。修法是把表格最小宽度从 1000 提到 **1060**（名称列 204 → 正文 184），
其余列宽一个不动；三个验收尺寸下名称正文都是 **184px**，内部横滚仍然存在。

#### 五处脚手架过期（不是产品回归）

1. `ui-check-widths` 用 `searchGroup.firstElementChild` 量搜索框：BoardUI 迁移后第一个孩子变成了 `sr-only` 的 `<legend>`（1px）。改为跳过 `LEGEND` 再量。
2. `ui-check-admin` 的假桥没有 `order_dictionaries`，`OrderEditor` 的 `setDict(null)` 在渲染时抛
   `Cannot read properties of null (reading 'project_contents')`，弹窗因此不出现。补齐字典 mock（类型 / 内容 / 级联映射）。
   **Rust 侧 `order_dictionaries` 的返回值不可能是 null，所以没有改产品代码**。
3. `ui-check-process` / `ui-check-pathdisplay` 仍以「采购」身份点「办理」。采购只建单、不参与办理链（T11 已明确），
   入口本来就该隐藏。两个脚本改为「摄影」身份。
4. `ui-check-process-roles` 仍在验证「办理弹窗内切换角色」。该入口现在**只给管理员**（普通用户用头像旁的「切换当前角色」）。
   脚本改为：普通多角色用户先在头像旁切到「美工」，再打开办理，断言出现「美工成品」区、弹窗内**没有**「以角色办理」、
   且 `process_context` 以「美工」重新取数。
5. `ui-check` 的假桥缺 `__TAURI_EVENT_PLUGIN_INTERNALS__`，React StrictMode 的卸载会调用 `unlisten` 抛
   `Cannot read properties of undefined (reading 'unregisterListener')`（首跑两条）。补上 `plugin:event|listen/unlisten` 与
   `unregisterListener` 桩后，控制台错误归零。

顺手清掉一处噪音：`index.html` 没有 favicon，Chromium 自动请求 `/favicon.ico` 报 404。直接复用 `public/brand/boardui_logo_circle.webp`
加 `<link rel="icon">`，`ui-check-admin` 的 `ERRORS: none` 从这条 404 变成真 0。

#### 验证

- 19 个 UI 脚本全部 exit 0（含 3 个严格回归：interactions 17/15 次内存命令、logtoggle 8 次、widths 三个尺寸 184px）；
- `PERF_BROWSER=bundle node scripts/perf-guard.mjs` 通过（1324 ms / 30 / 963）；
- `npm run verify` **6/6**（前端类型检查、Biome、build、cargo check、clippy、404 项 Rust 测试）。

改动文件 8 个：`src/screens/DashboardScreen.tsx`（表格最小宽度）、`index.html`（favicon）、
`scripts/{ui-check,ui-check-admin,ui-check-widths,ui-check-process,ui-check-pathdisplay,ui-check-process-roles}.mjs`。
**产品代码只有 2 行（表格类名 + favicon 链接）**，其余都是离线脚手架与过期角色模型的修正。

**边界**：这些脚本跑在 Chromium + 假 Tauri 桥上，不覆盖真实 WebView2、真实窗口尺寸 / DPI、真实键盘焦点链；
`ui-layout-probe` / `ui-shot` / `diag-first-load` / `perf-dashboard` / `perf-timeline` 是诊断或截图工具，不在本轮断言范围。

### 3.20 T26 · 关键 UI 回归自动化：自带离线 dev server，一条命令跑 5 个脚本

T25 把 19 个 UI 脚本跑绿了，但关键 5 个仍然依赖两样**不可提交**的东西：手动起的
`.mimosa/session-ui-20261108` dev server，以及那个目录里的临时入口页。仓库一旦 `git init`，
`.mimosa` 被忽略，这条回归线就断了。T26 把这三个缺口都补成仓库内的资产：

| 新文件 | 作用 |
| --- | --- |
| `scripts/ui-verify.html` | UI 回归专用入口：只加载 `/src/main.tsx`，**不自动安装夹具**（夹具仍由各脚本 `addInitScript` 注入）；CSP 放开内联脚本与本地 HMR websocket，避免假报错 |
| `scripts/ui-verify.vite.config.mjs` | 只服务前端的 Vite 配置：`envDir: false`（不读 `.env`）、root 指向 `desktop/`、缓存落在 `node_modules/.vite-ui-verify`、端口 1421 + `strictPort`；不启动任何后端 |
| `scripts/ui-verify.mjs` | 生命周期编排：`spawn` Vite → `fetch` 探活（最多 30 s）→ 依次跑 5 个脚本 → **无论成败都 taskkill 进程树**。失败时打印 dev server 输出并返回 exit 1 |

5 个脚本接收同一个入口 URL 与产物目录：`ui-check-interactions` / `ui-check-logtoggle` /
`ui-check-widths` / `ui-check-admin` / `ui-check-process`；产物统一落在 `devlogs2/ui-verify/`
（已进 `.gitignore`）。端口可用 `WMS_UI_PORT` 覆盖，被占用时因为 `strictPort` 会直接失败而不是
悄悄换端口。

#### 门禁接入

- `package.json` 新增 `test:ui`（只跑 5 个脚本）与 `verify:ui`（`verify --with-ui`）。
- `scripts/verify.mjs` 新增 `--with-ui`：全量模式下把 UI 回归作为附加项；`--fast` 跳过。
  默认 `npm run verify` 仍是 6 项，不为没有前端改动的人多付 90 秒。
- CI 的 `full` job（手动 / 每周）在 `verify:full` 之后追加 `npm run test:ui`，
  失败时连同 `devlogs2/ui-verify/**` 一起上传 artifact。**CI 仍未真跑**（仓库不是 git repo）。

#### 验证（全部实测 exit 0）

- `npm run test:ui` → 5/5：interactions 10/10/10/17/15 次内存命令、logtoggle 8 次、
  widths 三个尺寸名称正文均 184px、admin `ERRORS: none`、process 3 个动作 / 10 个路径节点；
- `npm run verify:ui` → **7/7**，其中「关键 UI 回归」步骤 **92.5 s**，其余 6 项与 T24 一致；
- 跑完 `curl http://127.0.0.1:1421/` 返回连接失败（`000`），确认进程树已清理；
- `npx biome lint scripts/ui-verify.mjs scripts/ui-verify.vite.config.mjs scripts/verify.mjs` → 0 问题。

**边界**：脚本仍跑在 Chromium/Edge + 假 Tauri 桥上，不覆盖真实 WebView2；`test:ui` 固定 1421 端口，
机器需要能启动 `msedge` channel（CI 的 `windows-latest` 自带）；剩余 14 个非关键脚本（登录页、
审批、尺寸、视频扫描等）仍是手动执行；`--with-perf` 依旧需要另起 1420 的 dev server，
没有并进这条自动化。

### 3.21 T27 · 工单详情把美工 / 剪辑状态拆开显示

反馈：「美工和视频状态是分开的」。但详情抽屉里能看到的只有一个 `当前状态`（`order.status`，全局流水线状态），
截图里那张单的全局状态是「后期重新剪辑」，美工那条线其实已经「美工已完成」——两条线的进度被一个全局状态盖住了。

后端其实一直分开算：`commands/board.rs` 的 `work_order_detail` 同时返回 `art_progress` / `edit_progress`
（`progress.rs` 的两套独立判定），列表页的两个进度列也一直是分开的。缺的只是详情页的呈现。

| 位置 | 改动 |
| --- | --- |
| 状态头卡 | 两枚无名胶囊改成带前缀的三行：`美工 <胶囊>` / `剪辑 <胶囊>`；前缀 `shrink-0 whitespace-nowrap`，抽屉缩到 400px 时不会把「美工」拆成两行 |
| 业务工单信息 | `当前状态`（全局）之后新增 `美工状态` / `剪辑状态` 两格，取 `detail.art_progress` / `detail.edit_progress` |
| `Card` 组件 | 标题栏改为 `flex-wrap`，按钮组整体换行而不是把标题挤成竖排（原布局在 400px 抽屉下把「当前状态」显示成「当前 / 状态」两行） |

**没有改后端**：`WorkOrderDetail` 早就带这两个字段，缺失纯粹是前端没渲染。

验证：`npm run test:ui` 5/5（`ui-check-interactions` 新增断言：详情抽屉必须同时出现「美工状态」「剪辑状态」且值分别为
「美工已完成」「剪辑进行中」）；截图确认状态头为「美工 美工已完成 / 剪辑 剪辑进行中」两行，业务信息格里
`当前状态 拍摄中 / 美工状态 美工已完成 / 剪辑状态 剪辑进行中`；`npx tsc --noEmit` 与 Biome 均 0 问题。

**边界**：状态头卡只加了前缀，没有给两条线各自的百分比条做视觉重排；`StepTrack` 的 6 步节点未动。

### 3.22 T28 · 办理弹窗识别两条流水线：合并审批不再只说「当前工单状态不允许」

反馈：「美工和视频状态是分开的」「没有识别剪辑状态」。截图里的工单是「后期重新剪辑 + 美工后期重新制作」，
合并审批（后期审批）的视频链审核块只显示一句「当前工单状态为【后期重新剪辑】，且没有待审核的提交记录」，
既没说明剪辑那条线在等什么，也没显示美工链现状。

**根因不是状态识别失败**：`progress.rs` 早已把两条线分开算，列表页两个进度列也一直正确。
问题在于 `process_context` 只返回 `OrderBrief`（含全局 `status` 与 `art_status`），
弹窗拿不到推导后的 `edit_progress`，只能用全局状态代替剪辑状态。

| 位置 | 改动 |
| --- | --- |
| `commands/flow.rs` | `ProcessContext` 新增 `art_progress` / `edit_progress`；新增 `progress_labels`，复用列表页同一套 `calculate_art_status` / `calculate_edit_status` + 日志证据 |
| `commands/board.rs` | `evidence_of` 由私有改为 `pub(crate)`，供 flow 复用（不复制判定逻辑） |
| `process/review/video_post.rs` | 门禁文案抽成 `review_gate_message`：状态为「后期重新剪辑」时改为「剪辑已被退回，正在等待重新剪辑并重新提交」，不再用通用句 |
| `ProcessDialog.tsx` | 头部描述改为 `状态 X · 美工 Y · 剪辑 Z`；审核块内追加一行 `美工 … · 剪辑 …`，可审核时也显示 |

**没有改判定规则**：门禁条件（`status == 视频后期审核中 || 最新相关日志是提交`）与 `calculate_edit_status`
的分支顺序都没动——Popup 里那条工单本来就该「不可审核」，缺的是把原因说清。

#### 新验证

新增 `scripts/ui-check-post-review.mjs` 并纳入 `npm run test:ui`（5 → 6 个脚本）：用双审批角色登录
（登录页合并成「后期审批」，所以不出现角色单选组），构造「后期重新剪辑 + 美工后期重新制作」的合并上下文，断言

- 头部同时出现 `美工 美工重新制作` 与 `剪辑 重新剪辑`；
- 视频链审核块出现「等待重新剪辑」；
- 审核块内出现 `美工 … · 剪辑 …` 两线现状；
- 切到「美工」页签后，审核块换成美工链自己的原因（`不在审批范围`）且仍显示两线现状。

Rust 侧新增 3 个单测（`review_gate_message` 的退回状态、通用状态、功能关闭三分支），lib 单测 145 → 148。

#### 验证

`npm run test:ui` **6/6**；`npm run verify:fast` 4/4（tsc / Biome / cargo check / clippy pedantic 全 0）；
`cargo test --lib` **148 passed**。截图确认头部为「状态 后期重新剪辑 · 美工 美工重新制作 · 剪辑 重新剪辑」。

**边界**：`cargo test --all-targets` 因本机正在运行的 debug 版 `workorder-desktop.exe` 占住产物被跳过
（`failed to remove ... os error 5`），本轮只跑了 lib 单测；审核块新增那行是纯文本，没有可点击交互。

### 3.23 T29 · 剪辑状态与审核门禁对齐：「已提交过」改为「最新一条事件」

反馈：「状态是审核中但是还是不可以审核」。截图里头部写 `剪辑 后期审核中`，审核块却写「剪辑已被退回，
正在等待重新剪辑并重新提交」。两句话互相矛盾，而门禁的判断才是对的。

**根因是两套口径**：

| 判定 | 旧规则 | 效果 |
| --- | --- | --- |
| 门禁 `orders::pending_edit_review` | 取**最新一条**剪辑链事件，是「提交」才算待审核 | 退回后 → 不可审核（正确） |
| 列 `progress::calculate_edit_status` | 只要**曾经**提交过就返回「后期审核中」 | 退回后仍显示审核中（错误） |

`calculate_edit_status` 是从 Python `main_window.py:3671` 逐行照搬的，
Python 版自身也有这个矛盾（`has_edit_submit` 一旦为真永不复位）。Rust 侧照搬后，
T28 又把列值放进办理弹窗头部，矛盾就从「列表页好看但错」升级成「弹窗自相矛盾」。

| 位置 | 改动 |
| --- | --- |
| `progress.rs` | `calculate_edit_status` 收集 `提交 / 退回` 事件时按 `timestamp` 取最新一条，`submitted` 只在最新是提交时为真；`LogEvidence` 新增 `timestamp` |
| `db/orders.rs` | `PROGRESS_ACTIONS` 从 6 类扩到 7 类（加 `视频后期审核退回`）；查询带出 `timestamp` |
| `commands/board.rs` | `evidence_of` 同带 `timestamp` |
| `orders.rs` | `pending_edit_review` 补文档与两条测试（退回 / 退回后重提），逻辑本身未改 |

`LogEvidence` 缺时间戳时退化为「保留先到者」——所有调用方都按时间倒序查询，
先到者就是最新，单测与集成夹具都不需要改。

#### 新增断言

- `progress.rs`：`rejected_submission_stops_showing_review_in_progress`——提交 → 退回后必须是「重新剪辑」，
  退回 → 重提后必须回到「后期审核中」；
- `orders.rs`：`pending_edit_review` 新增退回、退回后重提两条；
- `scripts/ui-check-post-review.mjs`：新增第二个场景「剪辑已重新提交但全局状态未回写」，
  断言审核块变为「可审核」、头部显示 `剪辑 后期审核中`、`视频审核通过` 的「执行」按钮真的可点。

#### 验证

- `cargo test --lib` **149 passed**；`clippy --all-targets -- -D clippy::pedantic` 0；
- `npm run test:ui` **6/6**（含上面两个场景，截图 `post-review-resubmitted.png` 显示「可审核」+ 执行按钮高亮）；
- `npm run verify:fast` 4/4。
- **`cargo test --all-targets` 与 `it-db --accept` 本轮未跑通**：本机正在运行的 debug 版
  `workorder-desktop.exe` 钉住了 `target\debug\workorder-desktop.exe`，cargo 无法替换产物
  （`failed to remove ... os error 5`）。关掉那个进程后按原命令重跑即可。

**对 Python 版的有意偏离**：剪辑进度从「曾提交」改为「最新事件」。不改的话，
退回后的工单会永远停在「后期审核中」，既不符合业务语义，也和审核门禁打架。
列表页这两列的其余分支顺序、全部标签文案保持不变。

### 3.24 T30 · 运行期切库 / 管理员密码落库 / 后端并发收窄 / UI 回归补两条

这一轮不是「拆文件」也不是「改视觉」，而是三件运维上真正会卡住人的事，外加把新增界面
纳入离线回归门禁。

**(1) 运行期切换数据库**（新增 `commands/database.rs` + `config.rs` 的 `DbTarget`）

以前换库只能改 `.env` 再重启；现在登录页底部有「测试库 / 生产库」徽标与「切换数据库」入口。

| 决策 | 理由 |
| --- | --- |
| 先探测再替换 | `db_switch` 先连目标库 + 查 6 张必需表；**探测失败保持原库不动**并返回原因，不会把应用切成一个连不上/缺表的库 |
| 不写 `.env` | 切库只在本次运行生效，重启回到 `DB_SWITCH` 指定的库；「切错了重启就恢复」比「写错文件再手改」可靠 |
| 清管理员会话 | 库里的密码摘要属于旧库，换库后旧令牌不该继续有效 |
| `Arc<MySqlPool>` + `RwLock` | `AppState` 的配置与池都改成可整体替换；读方拿的是 `Arc` 克隆，老池子在最后一批查询结束后自行释放，进行中的请求不被打断 |
| `prod` 标记由后端给 | 「哪个库是生产」写在 `DB_TARGETS` 里，前端只按 `prod` 渲染警示与二次确认，不在前端再比一次字符串 |

**(2) 管理员密码存数据库**（新增 `db/admin_auth.rs`）

| 项 | 实现 |
| --- | --- |
| 存储 | `app_system_settings.admin_password_hash`，`pbkdf2_sha256$<迭代>$<salt>$<hash>`（PBKDF2-HMAC-SHA256，210k 次） |
| 校验顺序 | 库里有摘要就用库里的，没有才回退 `.env` / 环境变量 / 凭据管理器；两处都空仍拒绝一切管理员登录 |
| salt | 不新增依赖，用「纳秒时间 + 栈地址 + 堆地址 + 进程内计数器」混合后 SHA-256 截断 16 字节 |
| 测试 | RFC 7914 的 PBKDF2-HMAC-SHA256 向量 + 摘要解析/篡改/迭代次数越界共 5 条 |
| 检查页 | `db/health.rs` 新增 `check_admin_password`，并把「缺设置表」做成第 5 个可修复项 `system_settings_table` |

**(3) 后端并发与查询收窄**

| 位置 | 改动 | 效果 |
| --- | --- | --- |
| `bootstrap` | 用户 / 角色 / 部门 / 最新版本 / 管理员摘要 5 个查询 `tokio::join!` | 把 4 个 RTT 压成 1 个 |
| `work_order_detail` | 主行 + 时间线 `try_join!`，审核反馈表失败只降级为空 | 老库没有反馈表也能打开详情 |
| `get_logs_by_order_ids` | 400 ID 分块不变，块间改 `join_all` 并发 | 多块 RTT 折成一块的时间 |
| `get_user_by_ip` | `TRIM(ip) = ?` 精确查一行，查不到才回退「全表 + trim 匹配」 | 每次办理不再拉整张用户表 |
| `get_work_order_by_id` | `expected_at` 直接按「有列」查，只在 `Unknown column` 时降级重试 | 省掉每次详情的 `information_schema` 探测 |
| 连接池 | `min_connections(2)` / `max_connections(10)` | 温手 + 给上面的并发留余量 |

**(4) 两处「看着像小问题、实际会漂」的修正**

- `useVirtualRows` 的 `rowHeight` 是假设值，占位高度按它算；实际行高若被 `td` 内边距撑高，
  上千行的累积误差会让滚动条滑块长度一直漂。`app.css` 给 `.wms-table-row > td` 也锁 32px，
  并把「这个值必须与 `rowHeight` 一致」写进两处注释。
- Vite 开发端口 `1420` 落在 Windows winnat/Hyper-V 的动态保留区间，会 `EACCES`；改 14200，
  `vite.config.ts` 与 `src-tauri/tauri.conf.json` 的 `build.devUrl` 同步。

**(5) UI 回归 6 → 8**

新增两条脚本并收进 `scripts/ui-verify.mjs` 的 `CHECKS`：

| 脚本 | 断言 |
| --- | --- |
| `ui-check-db-switch` | 底部徽标是「测试库」；弹窗顺序是测试库在前、生产库在后；默认选中当前库时按钮禁用；选生产库出现警告且按钮被锁；勾选确认后放开；点切换后弹窗关闭并给出「已切换到 …」 |
| `ui-check-db-prod-active` | 当前是生产库时徽标文案为「生产库」且用 `text-error-primary`；弹窗默认停在生产库；从生产库切回测试库**不需要**二次确认 |

两条脚本原来只 `console.log` 出观察值、端口写死 1420、输出目录写死临时路径；现在改成
`assert` 硬断言 + `${argv[3]}` 约定，失败即退出码 1，`npm run test:ui` 会整体报红。

#### 验证

```
npm run verify        # 6/6 全绿（typecheck / Biome / build / cargo check / clippy pedantic / 全量测试）
npm run test:ui       # 8/8 全绿（含上面两条新脚本）
cargo test --all-targets  →  465 passed / 0 failed（lib 156 + 各集成二进制）
```

## 四、需要如实说明的十三件事

### 4.1 CSS 体积 +4.03 kB（180.47 → 184.50 kB，+2.2%）

这是语义 token 桥接层的固有成本（`.dark` 块要把 BoardUI token 回映到旧深色基线，天然多一层声明）。视觉等价已由 §3.5 的 1388 元素比对 + 像素 diff 证明，判定可接受；若后续把 app.css 里剩余的原生规则也迁完、删掉 7 个 deprecated 别名，这部分会回落。

### 4.2 唯一可见视觉差异：lime / yellow 的明度

`#4ade80 → #7ccf00`（lime）、`#fbbf24 → #f0b100`（yellow）。原因：旧代码是手挑的 Tailwind 色号，新写法归到 BoardUI `status-*` token，而 BoardUI 的 lime/yellow 本身明度更高。这是**语义归位**（对齐组件体系官方色），不是错色。全项目仅此一处可见差异，已人工复核截图确认观感可接受。

### 4.3 BoardUI 0.5.9 没有 `text-text-brand`

品牌色文字只能用 `accent-300`（如 `DashboardScreen.tsx:554/600/619`）。后续升级 BoardUI 若补齐 `text-text-brand`，可回迁以统一语义。

### 4.4 CI 定义写好了，但一次都没真跑过

`.github/workflows/desktop-verify.yml` 是能被 `yaml.safe_load` 解析的合法工作流，结构上 3 个 job / 25 个 step，但它**从未在 GitHub Actions 上执行过**——仓库不是 git repo，没有远程、没有 runner。所以下面这些只能在真正跑第一次时才验证：

- runner 上 `vswhere.exe` 能否解析出 VS 安装路径（本机实测可以，但本机装的是 `E:\VisualStudio`，runner 是 `C:\Program Files\Microsoft Visual Studio\...`）；
- `Swatinem/rust-cache@v2` 对 `src-tauri/target` 的缓存命中率（本机 target 23 GB，从零编译要多久未测）；
- `npm ci` 在 runner 上对 `package-lock.json`（含 playwright 1.65 等二进制包）的安装耗时与是否要额外 `PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD`；
- `perf` job 里「同一步起 vite → 探活 → 跑 perf:guard → taskkill 进程树」这个 PowerShell 片段在 runner 的 `pwsh` 版本上是否行为一致（**本机已用 `pwsh -NoProfile -ExecutionPolicy Bypass -File` 全流程实跑通过：`VITE v7.3.7 ready in 1211 ms` → `TIME_TO_FIRST_ROW_MS 1863` / ROW_NODES 30 / TOTAL_NODES 962 → `性能闸门通过` → `cleanup done`，exit 0**）。

一句话：**定义是真的、命令是真的、本机对应的 PowerShell 片段也真跑过，唯独「在 GitHub 上跑」这件事没有证据。**

### 4.5 T17 的拆分会「净增」140 行，且正确性只由既有测试背书

两个次级 god module 拆完之后行数是**增加**的：`db.rs` 1562 → 1644（+82）、`admin_order.rs` 992 → 1050（+58），合计 **+140 行**（`db.rs` +82、`admin_order.rs` +58）。增的全是各文件的 `//!` 文档头、import 清单和 `pub(crate) use` re-export 表——**没有任何一行是新增逻辑**。这一点必须说清，否则「拆完反而变长」看着像失败。

正确性上的另一层限制：这类纯物理拆分**没有新增任何测试**，它靠的是「拆前拆后都 283 passed / clippy 0」来背书。而这 283 个测试里，与真实素材盘 `\\dabadoc` 相关的迁移、删除、清理链路本来就只在临时目录的单测与桩环境里验证过（见 §十 第二、三条）——**拆分没有让这些链路变得更可信，也没有让它们变得更不可信**，风险面完全没动。真正的收益是可读性与单文件规模（`db.rs` 1562 → 根文件 164、最大碎片 524；`admin_order.rs` 992 → 最大碎片 326），不是覆盖率。

### 4.6 T18 的行数增量比 T17 更大，而且仍然没有新增测试

`process.rs` 1472 → 1571（+99）、`db/health.rs` 524 → 577（+53），合计 **+152 行**，比 T17 的 +140 还多一点。原因相同：全是 5 份新的 `//!` 文档头、6 份 import 清单、根的 `pub use` 表和 9 个分段函数各自的签名与文档注释，**没有一行新逻辑**。

同时要说清另一点：T18 把 `check_database` 从一个 233 行的大函数拆成 9 个小函数，但**没有为任何一段新增单测**。这 9 段全部是「查 `information_schema` → 比对 → push 一条结果」，要真测只能连库；而连库路径上的覆盖由 `tests/db_check_it.rs`（24 passed，含 4 项修复的幂等二次调用）承担，它在 T18 前后都是绿的。换句话说：**拆分降低了阅读成本，没有提高任何一项的可信度**。

### 4.7 T19 同样没有新增测试，而且 `files.rs` 的拆分动了实现

T17 / T18 是纯物理搬移（函数体一字未改），T19 不是：`transfer_with_progress` 的 116 行循环体被重写成了
`for (index, item) in items.iter().enumerate() { on_step(index + 1, total); match transfer_item(...) }`。
语义等价由 `files.rs` 自带的 9 个临时目录单测保证（复制保源、移动删源并清空目录、移动绝不覆盖不同内容的文件、
移动跳过等价重复项、盘点跳过垃圾/`不通过`/符号链接、路径逃逸被拒、退回不覆盖、扩展名大小写不敏感），
它们在拆分前后都是绿的，但**没有任何一个新断言**——也就是说「重写后的分支覆盖 = 重写前」这件事只有既有测试背书。

另外两点仍需如实记下：

- `ItemOutcome` 的五个变体里，`Mismatch` 与 `Failed` 各自至少有一条单测命中（`move_never_overwrites_different_file`
  与 `escape_paths_are_rejected`），但 `Failed` 内部还有「源文件不存在」「建父目录失败」「复制/移动本身报错」三个子分支
  没有专门断言——这部分与拆分前一样盲。
- `commands.rs` 的 25 个测试搬到 `commands/tests.rs` 时只改了 `use`，一条断言都没动；它们覆盖的是
  会话决策、部门范围、角色动作白名单、`review_roots`、`named_table`、`version_gt` 这类纯函数，
  与「命令注册在哪个文件」无关，所以拆分对覆盖率没有影响，也没有改善。

### 4.8 T20 依然没有新增测试，而且它拆的是「最不该靠盲拆」的那两块

T20 是纯物理搬移（函数体一字未改、错误文案逐字保留），代价是 **+106 行**（`commands/maintenance.rs` 747 → 816、
`process/review.rs` 637 → 674），同样全是文档头、import 与 re-export。前四轮都一样，但这一轮的**风险面不同**，
必须单独说清：

- `commands/maintenance/disk.rs` 里的六条命令是**唯一会真删素材盘文件**的路径（`order_delete` / `order_path_delete` /
  `order_clean_video`），`create.rs` 是**唯一会迁移目录**的路径（`order_update` → `admin_order::update_order`）。
  这两组此前只靠「临时目录单测 + 桩环境」验证过，**从未对真实 `\\dabadoc` 执行过删除**（见 §十 与 §4.5）。
  拆成文件让它们更容易被审阅（审阅者打开 `disk.rs` 就知道这 195 行全会删东西），但**没有增加一行断言**，
  所以「拆分后的正确性 = 拆分前」这件事，仍然只由 `cargo test --all-targets` 的 283 passed 背书。
- `process/review/art_post.rs` 的 278 行里有一段 `run_transfer` + `transfer_or_error` 的搬文件逻辑，以及
  「两侧都齐才置美工已完成」的判定。它的覆盖来自 `process.rs` 的 10 个单测加上 `commands/tests.rs` 里对
  `review_roots` 的 5 个断言，**没有任何一个测试直接调用 `art_post_approve`**（它需要连库 + 真实目录）。
  换句话说：这三个新文件的可信度，与拆分前那个 637 行的整体**完全相同**，不多不少。
- 唯一实际变好的是**定位成本**：现在 `grep run_transfer src/` 命中 3 个文件而不是 1 个 637 行的大文件；
  `grep spawn_blocking src/commands/maintenance/` 能直接看出「5 处在 `disk.rs`、2 处在 `media.rs`」，
  而拆分前要在一个文件里数 10 处。这是可读性收益，不是可靠性收益，两者不能混为一谈。

### 4.9 T21 减免的 3 处豁免里，只有一处真有测试托底

`too_many_lines` 清零听起来像「质量债还完了」，但三处的可信度并不相同：

- `media_server.rs` 的 `handle_connection` 是**重写**（不是搬移），有 2 个单测真起服务器、真发请求、比对 200/206/416 三种响应，所以「拆完仍等价」这件事有断言背书。
- `lib.rs` 的 `run` 抽出 `setup_app` 是**纯搬移**，且 `setup_app` 刻意返回 `()` 而不是 `Result`——Tauri 要求 `setup` 闭包返回 `Result`，那层适配留在调用点的三行里（`setup_app(app); Ok(())`）。之所以不让它返回 `Ok(())`，是因为 pedantic 的 `unnecessary_wraps` 会直接报错：这个函数**永远成功**，配置缺失/连不上库都只记日志并落进 `AppState.connect_error`。也就是说「启动永远不失败」是原有设计，本轮只是把它写进类型里。
- `admin_order/create.rs` 的 `migrate_paths` 是**纯搬移 + 一处分层**：原来那段 15 行的内联闭包 `(|| -> std::io::Result<()> { ... })()` 变成了 `move_path` 函数，语义完全一致（先 `rename`，跨卷失败再 `copy_dir_all` + 删源）。它没有任何直接单测——`migrate_paths` 只在 `admin_order/mod.rs` 的 14 个测试里被间接用到（临时目录建目录 → 改名 → 断言搬没搬），**真实 `\\dabadoc` 上的整目录迁移仍未实跑**（这一条从 T9 起就没变过）。

换句话说：这一轮把「豁免清零」这个可量化指标兑现了，但它衡量的是「函数长度」，不是「测试覆盖」。`too_many_lines` 归零当天，全仓库仍是 **283 passed**，一个断言都没多。



### 4.10 T22 补了 23 个测试，但没有一条碰「真正危险的那一层」

T22 的定位是「拆手段用尽之后补覆盖率」，所以必须先说清它补的是哪一层：

- 三个目标全是**纯逻辑**：`FixKind` 是四个字符串与四个枚举值的映射；`move_path` / `rollback_moves` / `product_pair` 与 `transfer_item` 全部在 `std::env::temp_dir()` 下自建目录、断言完就删。没有一条测试连库、没有一条碰 `\\dabadoc`。
- 因此**真正危险的那几条链路依然没有断言**：① `migrate_paths` 在真实素材盘上「按 24 条模板路径判断哪一条存在、再逐条搬」的清单生成；② `transfer_item` 里跨卷时 `fs::rename` 失败后退化成「复制 + 删源」的回退分支——测试全在同一块盘的临时目录里，`rename` 必定成功，这条分支至今**一次都没被执行过**；③ `commands/maintenance/disk.rs` 的六条会真删素材盘文件的命令，仍只有「拒绝越界路径」「拒绝符号链接」「拒绝不存在的路径」这类负向断言。
- 数字上也别自我安慰：`too_many_lines` 归零那轮是「283 passed、断言一个没多」，这一轮是「335 passed、断言多 23 个」，但**多出来的 23 个都在 IO 的「正常路径」上**，没有一个是「出错之后仍安全」的断言。真正需要证据的地方（搬一半失败会不会留下半迁移目录、跨卷复制到一半断网会怎样）依然是空白。

换句话说：T22 让「纯函数与单条目的正常/非法输入」这一层从「靠读代码相信」变成「有断言背书」，这个收益是真的；
但它**没有**让「真实盘上的破坏性操作」变得更可信，那部分只能靠首次上线前拿一张废弃测试工单走完整流程来验收（见 §十）。

### 4.11 T23 真跑的第一件事，就是抓到一个会「删一半」的真缺陷

`admin_order/delete.rs` 的 `delete_order_paths` 原本这样判断要不要删：

```rust
let preview = delete_preview(key, product_path);   // 一次性快照
for entry in &preview.paths {
    if !entry.exists { outcome.missing.push(...); continue; }
    let target = Path::new(&entry.path);
    let result = if target.is_dir() { remove_dir_all(target) } else { remove_file(target) };
```

`entry.exists` 是**循环开始前**拍的快照。24 条模板路径里有 4 条嵌在另一条里面（见 §3.17），父目录被
`remove_dir_all` 整体删掉之后，轮到这些子路径时它们已经不存在了——于是 `remove_dir_all` 返回
`系统找不到指定的路径。 (os error 3)`，被当成失败计入 `outcome.failures`，函数返回 `Err`，
**工单记录因此保留（正确），但盘上已经删掉的那 20 条不会回滚（当时也没打算回滚）**：

```
delete_order: "4 个路径删除失败，工单记录已保留（未删除），请处理后重试：
…\01待审批\AC-9001 T1 验收工单改\01运营\不通过 删除失败：系统找不到指定的路径。 (os error 3)
…\02销售\不通过 删除失败：…(os error 3)
…\00待处理\AC-9001 T1 验收工单改\源文件 删除失败：…(os error 3)
…\01待审核\不通过 删除失败：…(os error 3)"
```

结果是「盘删了一半、库记录还在」——**最难收拾的中间态**：再点一次删除会报「路径不存在」，但工单删不掉；
手工清理又要把哪 20 条删过、哪 4 条没删记清楚。修法是六行：取到 `target` 之后**重新探一次** `target.exists()`，
不存在就归到 `missing` 而不是 `failures`，并写明「预览的 exists 是循环开始前的一次性快照」：

```rust
let target = Path::new(&entry.path);
if !target.exists() { outcome.missing.push(entry.path.clone()); continue; }
```

这条缺陷在 T1–T22 全部 402 个断言里从来没被触发过：`delete_order_paths` 的既有测试（`delete_refuses_missing_path`
/ `delete_refuses_path_outside_whitelist` / `delete_refuses_symlink_even_if_inside_whitelist` / `delete_refuses_traversal_variant_of_whitelisted_path`）
**全是负向的拒绝路径**，没有一个跑「真的删掉一整套嵌套目录」。这也是 §4.10 那句话的实例：不是「测试不够多」，
而是「没有一条测试走真实的破坏性路径」。修复后 `[6] 删除工单 OK：删 20 条路径，库记录已清`。

**仍要说清 T23 的边界**：它跑在 `desktop/.accept-vol` 与临时 MariaDB 上，24 条模板路径、8 个待清理文件、
1 张工单——**规模比真实场景小几个数量级**。真实素材盘上的并发（两个人同时删同一张单）、网络盘断连、
单目录上万文件、长路径（>260 字符）这几个场景仍未覆盖。

### 4.12 并发用例首跑就复现了 Windows 的 `os error 5`；离线预检改变了「离线删除」的旧结果

T24 的并发用例不是「补一条断言」：第一次真跑就失败了 11 条，错误全是
`删除失败：拒绝访问。 (os error 5)`。原因不是权限，而是 **Windows 上两个线程同时
`remove_dir_all` 同一个目录时，落败方拿到的是 `PermissionDenied` 而不是 `NotFound`**。
只把 `NotFound` 归入 `missing` 的修法在真实并发下不够；最终加的是
`remove_target` 的有界重试（100 ms × 20，每次复查 `exists()`），对方删完即转 `missing`。
修复前后：首跑 `68 passed / 1 failed`，修复后 `69 passed / 0 failed`。

第二条要说清的是**离线预检是行为变化**：旧代码在盘根整体离线时，删除会「全部 missing →
返回 Ok → 删库」，编辑会「全部跳过 → 改库」。这两种情况以前没有测试，所以这个行为从未被
当作缺陷；T24 之后它们会在碰盘前被拒绝并保留库记录。正常在线、目录为空的场景不变。
这把 T23 的「先删盘再删库」原则补完整了：**只有确认盘可达，才允许进入会改变库的操作**。

**T24 的测试边界**（不要读成「全部覆盖」）：

- 离线用例模拟的是「操作开始前盘根就不存在」，**不是操作中途断连**；SMB 在逐文件复制到一半时掉线，
  仍会以 `Err` 中止（删除不删库、迁移回滚），但「盘上已复制的半个文件」不会自动清理，需要人工处理；
- 并发用例是**同一进程两个线程**，不是两台电脑；跨机器的并发仍由「先删盘再删库 + `affected==0` 报错」兜底，
  但两台机器同时迁移同一张单的语义没有测试；
- 规模用例是 **2000 文件 / 30 层深路径**，不是真实素材盘的「单目录上万文件」；
- 离线预检只有「整体不可达」判定（默认盘根探四个子共享，任一可达即在线）；**单个子共享掉线的部分故障**
  未纳入判定。

### 4.13 T25 首跑 4 个失败，只有 1 个是产品问题

`ui-check-widths` 的两个失败里，一个是测试把 `<legend>` 当搜索框（脚手架），另一个是名称列正文 124px（真布局）；
`ui-check-admin` 是假桥没实现 `order_dictionaries`（脚手架）；`ui-check-process` / `pathdisplay` / `process-roles`
是角色模型变了（采购不能办理、弹窗内切换只给管理员）而脚本没跟（脚手架）。所以「4 个失败」不能写成「4 个 bug」。

这件事的教训和 T22/T24 是同一个：**测试资产也会过期**，而且过期的测试比没有测试更危险——它会把「入口按设计隐藏了」
报成回归，让人去改本来正确的权限逻辑。T25 的处理原则是：先判断是产品错还是脚本错，只改该改的那一边；
`ui-check-admin` 的字典崩溃没有顺手给前端加 `dict ?? empty`，因为 Rust 的成功返回不可能是 null，
加了只会掩盖假桥的缺口。

**T25 没有证明的事**：Chromium + 假桥不等于 WebView2 真容器；脚本固定 `1400×900` / `1500×950` 等少数尺寸，
没有真实 DPI 缩放、多屏拖拽、输入法候选框遮挡；19 个脚本里 6 个已收进 `npm run test:ui`（T26 + T28，自带离线 server），其余 13 个仍是手动执行。
仓库不是 git repo，所以这些脚本也无法在 CI 上守门。

## 五、有意保留项（不是漏做）

| 项 | 数量 | 保留理由 |
| --- | --- | --- |
| `text-[10px]/[11px]/[12px]` 字面量 | 20 处 | 1 处 10px 在 BoardUI 复合类里无对应档；14 处是「堆叠 label」（`flex flex-col gap-1` + 子 `Input`），换复合类会把控件高度 52.5 → 56 px、对话框 461 → 457.5 px；其余为保持同组胶囊/提示字号一致 |
| `LoginScreen.tsx:117` 阴影 `rgba(0,0,0,0.9)` | 1 处 | 阴影的透明层叠，非主题色 |
| `StatusPill.tsx:25-32` 的 `rgb(color, alpha)` | 3 处 | 颜色来自 `src/lib/statusMeta.ts` 的运行时状态色表，属数据驱动，无法静态 token 化 |
| `LoginScreen.tsx:111-112` 的 `#000` | 2 处 | mask alpha 停点（见 §3.5） |

**踩坑经验（写进代码规范）**：BoardUI 的复合排版类自带 `line-height` + `letter-spacing`，替换 `text-[Npx]` 时必须同时固定 `tracking-normal` 并按原值选 `leading`，否则整页位移。已在 `DashboardScreen.tsx:578/600/609/619/632/713` 等处落地验证。

## 六、验证矩阵（11/11 全绿，T14 后收进 `npm run verify`，T17–T26 复跑仍全绿）

| # | 项 | 命令 | exit | 结果（T14 实测） |
| --- | --- | --- | --- | --- |
| 1 | 类型检查 | `npx tsc --noEmit` | 0 | 0 诊断，10.8 s |
| 2 | 静态检查 | `npx biome lint` | 0 | **0 error / 0 warning / 0 info**，64 文件，3.7 s |
| 3 | 打包 | `npx vite build` | 0 | 12.5 s，13 chunk，主入口 66.94 kB，CSS 184.50 kB，无 500 kB 警告 |
| 4 | 全目标编译 | `cargo check --all-targets` | 0 | 0 warning，5.3 s（T1 时红转绿） |
| 5 | pedantic | `cargo clippy --all-targets -- -D clippy::pedantic` | 0 | **0 条**，8.0 s（T2 时 157 → 0） |
| 6 | 全量测试（无库） | `cargo test --all-targets` | 0 | **404 passed / 0 failed / 0 ignored**，11 二进制（145 lib + 69 accept_it + 190 其余）；T23 后 402，T24 在 `accept_it` 再补 2 个用例；验收用例在无 `WMS_ACCEPT` 时优雅 skip |
| 7 | **真库集成测试** | `npm run test:db:it` | 0 | **404 passed / 0 failed**，起临时 MariaDB 3316（T14 新增，T23/T24 后复跑） |
| 7b | **验收工单（真跑破坏性链路）** | `node scripts/it-db.mjs --accept` | 0 | **67 passed**，7 步全部打印 OK，跨卷回退分支首次真跑（T23 新增，见 §3.17） |
| 8 | 性能守门 | `PERF_BROWSER=bundle node scripts/perf-guard.mjs` | 0 | 2448 ms（阈值 3000），ROW_NODES 30 ≤ 120，TOTAL_NODES 962 ≤ 3000 |
| 9 | UI 交互脚本 | `node scripts/ui-check-interactions.mjs` | 0 | 10/10/10/17/15 次内存命令，0 次真实业务访问 |
| 10 | UI 日志脚本 | `node scripts/ui-check-logtoggle.mjs` | 0 | 8 次内存命令，0 次真实业务访问 |
| 11 | **关键 UI 回归（自动化）** | `npm run test:ui` | 0 | **6 个脚本全绿**，自带离线 dev server 与进程清理（T26 新增，T28 加合并审批，见 §3.20 / §3.22） |

**一条命令复现**（`scripts/verify.mjs`）：

```
npm run verify        # 1–6 项 → 6 项全绿，41.8 s
npm run verify:full   # 1–7 项 → 7 项全绿，~160 s（含真库）
npm run verify:ui     # 1–6 + 11 项 → 7 项全绿，~133 s（UI 步骤 92.5 s）
npm run test:ui       # 仅 11 项 → 6 个脚本全绿，~60 s
npm run verify:fast   # 1、2、4、5 项 → 4 项全绿，~26 s
```

汇总表实测输出：

```
✅ 前端类型检查 — 10.8s
✅ 前端静态检查（Biome） — 3.7s
✅ 前端构建 — 12.5s
✅ Rust 编译（全 target） — 5.3s
✅ Rust clippy pedantic — 8.0s
✅ Rust 全 target 测试 — 7.0s
✅ 真库集成测试 — 96.4s
⏭ UI 性能守卫 — 跳过：加 --with-perf 启用，需先 npx vite 起 dev server
✅ 关键 UI 回归（离线 6 脚本） — ~100s
```

**T17 后复跑（同一套命令，两遍都 exit 0）**：

```
npm run verify             → ✅ 6 项全部通过
  类型检查 13.3s / Biome 3.6s（64 文件 0 诊断）/ 构建 14.6s（13 chunk，主入口 66.94 kB，CSS 184.50 kB）
  cargo check 19.9s / clippy 7.3s（0 warning）/ cargo test 9.7s（283 passed）
npm run verify --with-db   → ✅ 6 项全部通过
  真库集成测试 96.7s，10 个 test result 行合计 283 passed，末行「[it-db] 集成测试全部通过 ✅」
```

**T18 后复跑（同样两遍都 exit 0）**：

```
npm run verify             → ✅ 6 项全部通过
  类型检查 14.5s / Biome 2.9s / 构建 14.4s / cargo check 17.4s / clippy 9.1s / cargo test 10.7s（283 passed）
npm run verify --with-db   → ✅ 6 项全部通过
  真库集成测试 87.1s，末行「[it-db] 集成测试全部通过 ✅」
```

**T19 后复跑（同样两遍都 exit 0）**：

```
npm run verify             → ✅ 6 项全部通过
  类型检查 15.0s / Biome 2.5s（64 文件 0 诊断）/ 构建 14.8s（13 chunk，主入口 66.94 kB，CSS 184.50 kB）
  cargo check 12.4s / clippy 7.1s（0 warning）/ cargo test 9.5s（283 passed）
npm run verify --with-db   → ✅ 6 项全部通过
  真库集成测试 70.6s，末行「[it-db] 集成测试全部通过 ✅」
```

**T20 后复跑（三遍都 exit 0）**：

```
npm run verify             → ✅ 6 项全部通过
  类型检查 12.6s / Biome 2.6s（64 文件 0 诊断）/ 构建 12.7s（13 chunk）
  cargo check 5.7s / clippy 11.1s（0 warning）/ cargo test 10.1s（283 passed）
npm run verify --with-db   → ✅ 6 项全部通过
  真库集成测试 50.7s，末行「[it-db] 集成测试全部通过 ✅」
npm run verify --fast      → ✅ 4 项全部通过
  类型检查 13.0s / Biome 3.5s / cargo check 5.9s / clippy 5.7s
```

**T21 后复跑（三遍都 exit 0）**：

```
npm run verify             → ✅ 6 项全部通过
  类型检查 12.9s / Biome 4.2s（64 文件 0 诊断）/ 构建 13.4s（13 chunk）
  cargo check 16.3s / clippy 5.8s（0 warning）/ cargo test 8.5s（283 passed）
npm run verify --with-db   → ✅ 6 项全部通过
  真库集成测试 85.9s，末行「[it-db] 集成测试全部通过 ✅」
npm run verify --fast      → ✅ 4 项全部通过
  类型检查 13.3s / Biome 2.2s / cargo check 5.7s / clippy 5.8s
```

T22 后复跑（2026-11-15 18:30–18:45，全部实测 exit 0）：

```text
cargo test --all-targets -- --test-threads=1  → ✅ 10 二进制 335 passed / 0 failed
  145 lib（+23）/ 0 main / 27 dashboard_it / 28 db_check_it / 27 dict_it
  / 27 logs_it / 32 media_it / 27 perf_it / 10 report_it / 12 video_scan_it
cargo clippy --all-targets -- -D clippy::pedantic → ✅ 0 warning
npm run verify            → ✅ 6 项（13.6 / 2.4 / 13.2 / 17.4 / 6.2 / 8.4 s）
npm run verify:full       → ✅ 6 项（真库集成测试 50.9 s）
npm run verify --fast     → ✅ 4 项（13.3 / 2.2 / 5.7 / 5.8 s）
```

23 个新测试没有一条碰真实盘或真实库：`FixKind` 是纯字符串映射，`move_path` / `rollback_moves` / `product_pair`
与 `transfer_item` 全部在 `std::env::temp_dir()` 下自建目录、跑完删掉。`media_it` 的 32 与 5 个 db 类集成测试的
27/28 里，涨上去的那部分是同一批断言被 `#[path]` include 重复计入（见 §3.16 与 §4.10）。

T23 后复跑（2026-11-15 19:00–19:35，全部实测 exit 0）：

```text
cargo test --all-targets -- --test-threads=1  → ✅ 11 二进制 404 passed / 0 failed
  145 lib / 0 main / 67 accept_it（新增）/ 27 dashboard_it / 28 db_check_it
  / 27 dict_it / 27 logs_it / 32 media_it / 27 perf_it / 10 report_it / 12 video_scan_it
cargo clippy --all-targets -- -D clippy::pedantic → ✅ 0 warning
npm run verify                     → ✅ 6 项（15.8 / 3.7 / 14.9 / 16.2 / 6.7 / 33.2 s，cargo test 涨到 33.2 s 是多了一个二进制）
npm run verify:full                → ✅ 6 项（真库集成测试 50.9 s）
node scripts/it-db.mjs --accept    → ✅ 67 passed，末行「[it-db] 验收工单全部通过 ✅」
```

`accept_it` 那 67 里的 64 个不是新的：`#[path]` include 了 `admin_order/mod.rs`（22）、`paths.rs`（7）、
`permissions.rs`（5）、`video_scan.rs`（4）等，它们的单测又被带进来跑了一遍——与 §八 第 33 条同一个现象，
**`accept_it` 真正独有的断言只有 3 个**（那条 7 步生命周期 + 跨卷回退 + 权限/扫描跟根走）。
不带 `WMS_ACCEPT` 时这三个用例打印「跳过」并 ok，实跑 `cargo test --test accept_it` 得 67 passed，两道闸都验证过。

T21 改的三个文件都是 `cargo test` 直接覆盖的：`lib.rs` 的 `setup_app` 不影响测试（`run` 不被测试调用），
`media_server.rs` 的 2 个单测（含真起服务器那条）拆分前后都绿，`admin_order/create.rs` 的 `migrate_paths`
被 `admin_order/mod.rs` 的 14 个临时目录测试间接覆盖、同样全绿。

T20 拆完 `commands/maintenance.rs` 之后，`commands/tests.rs` 里那 9 个针对 `CREATE_ORDER_ROLES`（5 处）、
`review_roots`（5 处）、`write_scan_report`（4 处）的断言仍全绿——这三个名字现在分别住在 `create` / `media` / `scan`
三个子模块里，根文件靠 3 条 `#[allow(unused_imports)]` 的 `pub(crate) use` 把它们重新导出，`tests.rs` 一字节未改。

T19 拆完 `files.rs` 之后，`media_it` 的 23 个断言仍全绿——它是唯一用 `#[path = "../src/files.rs"]` 把整个文件
include 进测试 crate 的地方，也是这次拆分里唯一「测试 crate 也要跟着解析子模块路径」的场景（见 §八 第 16 条）。

T18 把 `check_database` 拆成 9 个分段函数后，`db_check_it` 的 24 个断言（含 4 项修复的幂等二次调用）仍全绿——这 4 项修复走的是 `apply_fix`，与拆分后的 `check_*` 系列读的是同一批 `information_schema`，覆盖没有被稀释。

上表第 4–6 项耗时在 T17 后比 T14 略涨（`cargo check` 5.3 → 19.9 s），原因是拆分后是一次**全量重编**（源文件集合变了，增量缓存失效）；第二次复跑即回落到 10.4 s。这不影响结论，只是别拿首跑数字当常态。

**关于"真 0"的自证**：pedantic 的 0 不是假 0 —— 同一命令追加 `-W clippy::unwrap_used` 会如实报 108 条（`scripts/clippy90.cmd` 已修成 `cargo.exe clippy`；旧的 `cargo-clippy.exe %*` 形式会不透传参数、退化成裸 `cargo check` 而假报 0，见 §3.9）。测试的 0 failed 也不是假绿 —— 第 7 项在真库上真跑，5 个集成测试的断言（行数、键集、过滤、幂等、扫描对照）全部实际生效。

**合规**：全程只读真实素材盘 `\\dabadoc` 与生产库（`DB_HOST` 默认 192.168.0.54 从未被连接）；真库测试用 `127.0.0.1:3316` 的一次性实例，数据目录在 `desktop/.it-db`（已 gitignore），跑完 `taskkill` 收尾；未跑 git（仓库不是 git repo）、未 `cargo clean`（`src-tauri/target` 23 GB 保留）、未删 `dist`。

## 七、后续建议（按严重度排序）

### 7.1 ✅ async 阻塞 IO（T9 已全部闭环）

下表是随后 T9 完成的实际治理结果；T3 收尾时的原始 10 条清单保留在 §7.2 作历史快照。

做法与 T3 一致：能拆的拆成同步私有 `fn`，整体 `spawn_blocking(move || …)`；
> 阅读提示：下表「现在的落点」里的 `commands.rs` 是 T9 时刻的文件名。T13 拆分后，`order_path_check` / `review_media_files` / `preview_media_file` / `order_path_delete` / `order_clean_video` / `order_delete_preview` / `order_clean_preview` / `path_permission_check` / `video_scan_*` 这些都迁到了 `commands/maintenance.rs`，`process_context` / `process_order` 迁到了 `commands/flow.rs`；`spawn_blocking` 的分布因此变成 `commands/maintenance.rs` 10 / `commands/flow.rs` 2 / `process.rs` 3 / `process/review.rs` 3 / `admin_order.rs` 2，总数仍是 20。
`JoinError` 统一转 `String`；所有面向用户的错误文案、判定顺序逐字保留。

> 落点列里的 `admin_order.rs` 是 T9 时刻的文件名。**T17 把它拆成了 `admin_order/{create,delete,clean,inspect}.rs`**：`migrate_paths` / `update_order` → `admin_order/create.rs`，`delete_order_paths` / `delete_order` → `admin_order/delete.rs`，`order_log_rows` / `inspect_paths` / `delete_checked_path` → `admin_order/inspect.rs`，`clean_preview` / `clean_video_source` → `admin_order/clean.rs`。`spawn_blocking` 总数仍是 20。

**`spawn_blocking` 计数（与 `/tmp/t9_backup_rs` 备份逐文件核对）：`commands.rs` 3 → 12（+9）、`process.rs` 0 → 6（+6）、`admin_order.rs` 0 → 2（+2），合计 3 → 20，新增 17 处。**

| 原清单项 | 落地方式 | 现在的落点 |
| --- | --- | --- |
| `path_report` 逐目录 walk | 拆成 `order_log_rows`（async，只查日志表）+ `inspect_paths`（sync，纯磁盘 walk）；命令内先 `await` 查日志，再 `spawn_blocking(inspect_paths)` | `admin_order.rs` `order_log_rows` / `inspect_paths`；`commands.rs` `order_path_check` |
| `update_order` 改名迁移（含整目录 copy + 失败回滚） | 抽出 `pub fn migrate_paths(old, new_key, old_product_path) -> Result<MigrationOutcome, Str>`（纯磁盘），`update_order` 内 `spawn_blocking` 调它，之后才走 SQL；回滚语义不变 | `admin_order.rs` `migrate_paths` + `update_order` |
| `delete_order`（递归删除 + 删库） | 拆成 `pub fn delete_order_paths`（全部 fs 工作）与 async `delete_order`（先 `spawn_blocking` 删文件，成功后再 `DELETE`）；`??` 双问号让 `JoinError` 与业务错误分层 | `admin_order.rs` `delete_order_paths` / `delete_order` |
| `review_media_files` 500 文件递归列举 | 整个 roots 循环（含 `list_media` 与目录收集）移入 `spawn_blocking`，返回 `(dirs, collected)` | `commands.rs` `review_media_files`（`let (dirs, mut collected) = …`） |
| `delete_checked_path` 递归删除 | `spawn_blocking` + `??`；`key`/`args.path` 先 clone 给闭包，日志里仍用原值 | `commands.rs` `order_path_delete` |
| `clean_video_source` 逐文件搬移 | `spawn_blocking`（`fs_key` 克隆，`key` 留给审计日志） | `commands.rs` `order_clean_video` |
| `delete_preview` 列举待删 | 整个函数体就是一个 `spawn_blocking` 表达式 | `commands.rs` `order_delete_preview` |
| `clean_preview` 统计非 `.drp` | `spawn_blocking` 后再 `Ok(preview)` | `commands.rs` `order_clean_preview` |
| `resolve_preview_path` 白名单解析 + `canonicalize` | 解析循环移入 `spawn_blocking`，命中后回异步侧做 asset scope 放行与媒体服务器登记；`last_err` 种子串 `"文件不存在"` 保留 | `commands.rs` `preview_media_file` |
| `permissions::expand_targets` / `share_reachable` | 三步（expand → check_all → share_reachable）合并进**同一个** `spawn_blocking`，只跨一次线程边界 | `commands.rs` `path_permission_check` |
| `process::photo_context`（8 个摄影师目录） | 目录收集 + 8 次 `scan_stock` 移入 `spawn_blocking`；`feature_enabled` 仍在异步侧 | `process.rs` `photo_context` |
| `process_context` 的 `ROLE_OPS/SALES` 待领取扫描 | 就地 `spawn_blocking(scan_stock)` | `commands.rs` `process_context` |
| `process::edit_context`（5 个目录） | `edit_context` 保持同步 `fn`，调用点 `spawn_blocking`（`order.clone()` 进闭包） | `commands.rs` `process_context` |

同时**顺手一并治理**（不在原 10 条清单，但同属「async fn 里做同步 fs」）：

- `process::art_context` / `art_post_review_context` / `video_review_context` / `video_post_review_context` —— 4 处上下文里的 `scan_stock` 全部进 `spawn_blocking`，错误串 `美工上下文线程异常` / `美工后期审批上下文线程异常` / `视频审核上下文线程异常` / `视频后期审核上下文线程异常`。
- `process::photo_upload` —— 「上传前先数一遍摄影师目录里有没有文件」的 `scan_stock` 进 `spawn_blocking`；「目录为空 → 报错」的文案与位置不变。

**仍未治理（明确不在本轮范围）**：`video_scan.rs:230 scan_video_sources` 的**唯一**异步调用点 `commands.rs` 已在 T3 包了 `spawn_blocking`；`commands.rs:2142` 那处是 `export_scan_report` 内部的 **同步** 私有 fn，本身只在阻塞线程里跑，属正确形态。其余 `std::fs` 调用全部落在同步 `fn` 或单测里。

### 7.2 原始清单（T3 收尾时的快照，已被 §7.1 取代）

> 注意：下表里的 `commands.rs:xxxx` 行号是 T3 时刻的。T13 后这些命令已迁到 `commands/maintenance.rs`（`order_path_check` / `review_media_files` / `preview_media_file` / `order_path_delete` / `order_clean_video` / `order_delete_preview` / `order_clean_preview` / `path_permission_check` / `video_scan_*`）与 `commands/flow.rs`（`process_context` / `process_order`）；T17 后 `admin_order.rs:xxx` 的落点也按职能散到 `admin_order/{create,delete,clean,inspect}.rs`。**三个层次的路径都失效了，只看函数名。**

| 严重度 | 位置 | 阻塞操作 |
| --- | --- | --- |
| 🔴 最重 | `commands.rs:1723` → `admin_order::path_report`（`admin_order.rs:683`） | 逐目录 walk，路径检查会遍历整棵工单目录 |
| 🔴 高 | `commands.rs:1574` / `:1638` / `:1708` → `create_order` / `update_order` / `delete_order`（`admin_order.rs:103` / `158` / `353`） | 建单会**整目录拷贝**，编辑改名会触发迁移 |
| 🟠 中高 | `commands.rs:1881` → `crate::files::list_media(&root, LIMIT)`（`review_media_files` 内循环） | 最多 500 文件的递归列举 |
| 🟠 中高 | `commands.rs:1745` → `admin_order::delete_checked_path`（`admin_order.rs:703`） | 递归删除 |
| 🟠 中高 | `commands.rs:1794` → `admin_order::clean_video_source`（`admin_order.rs:467`） | 清理视频源，逐文件搬移 |
| 🟡 中 | `commands.rs:1695` → `delete_preview`（`admin_order.rs:317`） | 删除前预览，列举待删 |
| 🟡 中 | `commands.rs:1767` → `clean_preview`（`admin_order.rs:445`） | 清理前预览 |
| 🟡 中 | `commands.rs:1954` → `files::resolve_preview_path`（`preview_media_file` 内） | 白名单解析 + `canonicalize` |
| 🟡 中 | `commands.rs:2190` / `:2196` → `permissions::expand_targets` / `share_reachable`（`path_permission_check` 内） | `check_all` 已 spawn_blocking，但这两步仍在 async 体内 |
| 🟢 轻 | `commands.rs:1331-1355` → `process::photo_context`（注释自述「内部会遍历 8 个摄影师目录」）与 `:1358` `paths::scan_stock` | 办理上下文页每次打开都盘一次 |

建议做法与 T3 一致：把同步部分抽成私有 `fn`，整体 `spawn_blocking(move || …)`，`JoinError` 转 `String`，错误文案逐字保留。**（该建议已在 T9 全部执行完毕，实际落点见 §7.1 的对照表。）**

### 7.3 其他未做项

- ✅ **god module 拆分（已闭环，T13 + T17 + T18 + T19）**：T13 把 `commands.rs` 2744 → **1119** 行、`process.rs` 2075 → **1472** 行，切成 5 个子模块（`commands/settings.rs` 354 / `commands/maintenance.rs` 747 / `commands/flow.rs` 365 / `commands/session.rs` 258 / `process/review.rs` 637）；T17 再把两个次级大头拆开——`admin_order.rs` 992 → `admin_order/` 5 个文件（230 / 326 / 135 / 136 / 223）、`db.rs` 1562 → 根 **164** + `db/` 5 个文件；T18 拆完 `process.rs` 1472 → 根 **440** + `process/` 5 个文件，并把 `check_database` 的 233 行单函数分段成 9 个小函数；T19 拆完最后两个——`commands.rs` 1119 → 根 **28** + `commands/` 4 个新文件（`state` 253 / `board` 289 / `shell` 172 / `tests` 403）、`files.rs` 833 → 根 **353** + `files/` 4 个文件（`transfer` 241 / `media` 182 / `reject` 69 / `inventory` 64），并把 `transfer_with_progress` 的 116 行逐条目分支抽成 `transfer_item`，**`too_many_lines` allow 因此从 5 处一路降到 3 处**；T20 把最后两个「按风险面混装」的大文件拆开——`commands/maintenance.rs` 747 → 根 **30** + `commands/maintenance/` 5 个文件（`media` 260 / `disk` 195 / `create` 163 / `scan` 94 / `permission` 74）、`process/review.rs` 637 → 根 **23** + `process/review/` 3 个文件（`art_post` 278 / `video` 196 / `video_post` 177）。行为与文案零变化（`files.rs` 那一处是重写但语义等价，见 §4.7），每轮全量验证 283 passed + clippy 0（做法见 §3.8 / §3.11 / §3.12 / §3.13 / §3.14）。**仍然 >400 行的 9 个文件**（全部 ≤ 577）：`db/health.rs` 577、`progress.rs` 492、`reports.rs` 474、`paths.rs` 468、`video_scan.rs` 454、`process.rs` 440、`orders.rs` 436、`media_server.rs` 427、`commands/tests.rs` 403。T21 再把仅剩的 3 处超长函数抽成私有 fn：`lib.rs` 的 `run` 116 → **73**（`setup` 闭包抽成 `setup_app`）、`media_server.rs` 的 `handle_connection` 141 → **73**（拆出 `read_request_head` / `RequestHead` / `resolve_range` / `write_unsatisfiable` / `write_response_head` / `stream_body`）、`admin_order/create.rs` 的 `migrate_paths` 87 → **47**（拆出 `move_path` / `rollback_moves` / `product_pair`），**全仓库 `too_many_lines` 豁免 3 → 0**，`src/` 里连「待拆分」标记也一并删掉了。T22 不动文件结构、只补单测：`db/health.rs` 577 → **635**、`files/transfer.rs` 241 → **421**、`admin_order/mod.rs` 231 → **399**，全仓库 Rust（`src` + `tests`）14215 → **14622**（+407，全部是断言与文档注释）。**「拆文件」与「抽私有 fn」两个手段现在都已用尽**：剩下的最大单文件 577 行（`db/health.rs`）是 9 个函数加起来的高度，不是单个函数的长度；再往下只能靠加测试（当时 283 passed 就是天花板）或改架构。**T22 把「加测试」这一层补上了**：给 `FixKind`（4）、`admin_order/create.rs` 的三个迁移助手（10）、`files/transfer.rs` 的 `ItemOutcome`（9）各补白盒单测，lib 单测 122 → 145、全量 283 → 335（含 `#[path]` 重复计入）。**仍然缺断言的是「必须碰真盘或真库」的那一层**：`migrate_paths` 在真实 `\\dabadoc` 上的清单生成、`transfer_item` 跨卷 `rename` 失败后的「复制 + 删源」回退分支、`commands/maintenance/disk.rs` 六条真删盘命令——本机没有第二块卷、也不碰真实素材盘，这三块只能留给首次上线前的验收工单（见 §十）。**T23 就把这张工单做了**：用户批准验收工单但同时要求「不得写真实素材盘」，于是先把盘根从写死的 `const VOLUMES` 改成读 `WMS_VOLUMES` 的 `paths::volumes()`，再把盘根指到 `desktop/.accept-vol`、库指到临时 MariaDB，用一张 `AC-9001` 工单把「建单 → 造 24 条模板路径素材 → 路径检查 → 改名触发整目录迁移 → 清理视频源 → 删除整单」端到端真跑了一遍，那条跨卷 `rename` 回退分支（源 `C:` → 目标 `E:`）也第一次真跑；**过程中抓到并修掉一个会「删一半」的真缺陷**（`delete_order_paths` 用预览快照的 `exists` 判断，父目录整删后嵌套子路径报 `os error 3` 整体中止，留下「盘删了一半、库记录还在」的中间态，详见 §4.11），全量测试因此从 335 涨到 **402**（含 `accept_it` 一个二进制 67 个，真正独有的是 3 个）。**这条闭环的边界**：跑在临时目录与临时库上，规模比真实场景小几个数量级——并发、网络盘断连、单目录上万文件、超长路径这四类仍未覆盖（见 §十 ⑮）。**T24 又把其中三类补上了**：盘根离线时删除/编辑/清理/删路径一律在碰盘前拒绝；并发删除把 `NotFound` 与 Windows 的 `PermissionDenied` 都收敛为 `missing`（有界重试），`UPDATE` 影响 0 行时回滚已迁移目录；验收扩到 2000 文件 + >260 字符深路径，`accept_it` 67 → 69、全量 402 → 404。长路径另行实测：Rust std 的 `maybe_verbatim` 已自动处理 452 字符路径，不需要改代码。仍未覆盖的是「操作中途断连」「跨机器并发」「真实上万文件」与真实 `\\dabadoc`，见 §4.12 与 §十 ⑮/⑯。
- ✅ **前端缺静态检查（已闭环）**：T11 引入 Biome 2.6.7（`desktop/biome.json`，`formatter` 刻意关闭以免一次 `--write` 重排 6000 行），基线 51 errors / 34 warnings / 59 infos，T12 全部清零；已接进 `npm run lint` / `lint:fix` / `check`。做法见 §3.7。
- ✅ **质量门固化（已闭环，T14）**：`npm run verify` / `verify:fast` / `verify:full` 三条命令覆盖 §六 全部 10 项，任一步非零即整体失败并打印耗时汇总。做法见 §3.9。
- ✅ **无 CI（T15 已补上工作流定义，只差仓库初始化）**：仓库仍不是 git repo，所以没有任何流水线真的跑过。T14 把门禁收敛成 `npm run verify`（`verify:fast` / `verify` / `verify:full` 三条），T15 把工作流写成 `.github/workflows/desktop-verify.yml`（3 个 job：`static` 走 fast 每 PR 跑；`full` 手动 + 每周跑并含临时 MariaDB 集成测试；`perf` 手动跑性能守卫），YAML 已 `yaml.safe_load` 校验。**剩下的唯一动作是仓库主人决定是否 `git init` + 推到 GitHub**；推上去当天工作流即生效，不需要再改任何命令。做法与两个必须在 runner 上就地修的本机路径问题见 §3.10。
- ✅ **`.mimosa` 状态目录污染（已闭环）**：T11 清掉落在**源码目录**里的 `desktop/src-tauri/src/.mimosa`（32 K，6 个 hook-state json + 2 个 `.baseline/*.source` blob，先 `cp -r` 到 `/tmp/mimosa_quarantine/` 再删，可回滚）；另三处（`./.mimosa` 6.1 M、`./desktop/.mimosa` 1.3 M、`./desktop/src-tauri/.mimosa` 864 K）保留——它们是工具运行期状态，不该进源码树但也不该由本轮删。`desktop/.gitignore` 已追加 `.mimosa/`。其余三处是否一并清理取决于团队是否改用统一的 workspace 根，属环境约定问题。
- ✅ **perf-guard 不再绑死本机 msedge（已闭环）**：`scripts/perf-guard.mjs` 现在支持 `PERF_BROWSER`（空=msedge / `bundle`=playwright 自带 chromium / 其他值当 channel 用）、`PERF_URL`、`PERF_ROWS`、`PERF_MAX_TOTAL_NODES` / `PERF_MAX_ROW_NODES` / `PERF_MAX_FIRST_ROW_MS` / `PERF_TIMEOUT_MS` 全套环境变量覆盖；浏览器起不来不再是崩溃，而是 **exit 2**（与阈值失败 exit 1 区分）并打印三条可照做的修法。`npm run verify --with-perf` 默认就用 `PERF_BROWSER=bundle`。实测 `time to first row` 2448 ms（阈值 3000）、ROW_NODES 30、TOTAL_NODES 962 全达标。
- ✅ **集成测试可真跑（已闭环，T14）**：`npm run test:db:it` 会下载便携版 MariaDB 11.4.5（首次 ~90 MB，缓存进 `desktop/.it-db`）、起 `127.0.0.1:3316` 临时实例、跑完 000–004 迁移 + 夹具、再以 `WMS_DB_IT=1` 跑 `cargo test --all-targets`，结束 `taskkill` 收尾。**5 个集成测试全部真跑：283 passed / 0 failed**（96.4 s）。不依赖 Docker / WSL / 本机 MySQL（本机三者都不可用，已实测）。做法与三个 schema 坑见 §3.9。
- ✅ **既有 UI 脚本失效（已闭环）**：`scripts/ui-check-interactions.mjs` 与 `ui-check-logtoggle.mjs` 原会超时，原因是脚本以「采购」身份点「办理此工单」，而 `src/lib/types.ts:220` 的 `PROCESS_ORDER_ROLES` 不含采购（后端本身就会拒绝，见 `commands.rs:1331` 上方「采购只建单，不参与办理链」）。T11 让脚本对齐真实权限而非放宽前端：采购菜单改「三项在 + 反向断言无办理入口且能建单」，只读办理段身份改「摄影」且 `enterUser` 不传角色（单角色账号不渲染 `RadioGroup`，传了必超时）。改后两个脚本全绿（10/10/10/17/15 与 8 次内存命令，0 次真实业务访问）。做法见 §3.7。

## 八、踩坑经验（避免后人重犯）

1. **`cargo clippy --fix` 在无 VCS 仓库不可用**（`no VCS found … pass --allow-no-vcs`）。手工套 JSON 建议时按字节偏移拼接会把中文注释里的 `doc_markdown` 反引号搅坏——本轮共修 10 行：`commands.rs:1977`、`config.rs:52`、`db.rs:609/610/797`、`orders.rs:222`、`process.rs:275/804/964/1674`。
2. **`vite.config.ts` 的 `manualChunks` 不能写正则字面量**，否则 esbuild 解析配置时直接报 `Syntax error "/" vite.config.ts:39:33`。用字符串切分取包名。
3. **cargo 必须走 1.90 工具链且 cwd 必须是 `src-tauri`**：PATH 上的 `cargo` 是 1.88 且会遮蔽 rustup；`scripts/cargo90.cmd` / `clippy90.cmd` 只负责 vcvars64 + PATH 前置，**不会 cd**，从 `desktop/` 调用会报 `could not find Cargo.toml`。
4. **BoardUI 复合排版类自带 line-height / letter-spacing**，替换 `text-[Npx]` 必须同时固定 `tracking-normal` 并按原值选 `leading`（见 §五）。
5. **`spawn_blocking` 的闭包只能 `move`，之后原值不可用**。T9 里连踩两次：`order_path_delete` 把 `key` 和 `args.path` 移进闭包后还要写审计日志（改 clone 给闭包、原值留给 `format!`）；`order_clean_video` 同理（`fs_key` 克隆，`key` 留审计）。规则：**闭包里只用克隆副本，日志/后续 SQL 继续用原值**。
6. **`let (a, b) = spawn_blocking(...).await?` 解构出来的绑定不是 `mut`**。`review_media_files` 里 `collected` 之后要 `truncate`，必须写成 `let (dirs, mut collected) = …`，否则报 `E0596 cannot borrow as mutable`。
7. **拆异步函数时 `too_many_lines` 的 `#[allow]` 要跟着走**：`update_order` 的 allow 在把磁盘逻辑抽成 `migrate_paths` 之后应挪到后者，否则新函数超 100 行又会冒新警告（pedantic 门槛下超长是硬红线）。
8. **`??` 是 `spawn_blocking` 双层结果的正确写法**：外层 `Result<Result<T, E>, JoinError>`，`.map_err(JoinError→String)??` 先解线程崩、再解业务错，两层错误文案互不覆盖。
9. **子 agent 会在 `claim_task` 之后结束回合而不提交 `update_task`**（本轮 t7/t8/t10 各踩一次，共三次）。表现为任务停在 `claimed` / `in_progress`、`wait_agent` 反复返回 `noProgress reason:"no-active-peer"`、`send_message` 偶发报 `active teammate not found`（而状态面板仍显示 working）。结论：**任何收口任务都直接 `agent_teams_reassign_task(assignee="captain")` 由 captain 自己做**，不要重试到成员上。另：`update_task` 提交 implementation 时 `acceptanceResults` 必须一项不少地覆盖 contract 的全部 acceptance；`changedPaths` 里每个路径必须在任务 `inScope` 内（否则先 `agent_teams_amend_task` 扩 inScope）。
10. **React `key={index}` 改内容 key可能反而重复**：fixture 的 12 条日志同一秒、同一人、同一动作，`timestamp-action_type-user_name` 拼出来是同一个值，React 直接报 `Encountered two children with the same key`（ui-check 断言把它当错误抓出来了）。正确做法是**「内容 + 出现序号」**：`Map<base, count>` 累计成 `base#nth`，且其它依赖序号的地方（如 `logs.map((log, index) => key={keys[index]}`）要保留 `index` 形参。派生 `useMemo` 必须放在任何 early return **之前**，否则 `lint/correctness/useHookAtTopLevel` + `tsc TS2448`。
11. **Biome 的自动修复有 safe / unsafe 之分**：`style/useTemplate` 等 54 条只有加 `--unsafe` 才会真改（否则 `--write` 只说 `Found 54 infos / No fixes applied`）。而 `biome-ignore` 注释必须贴在**被判定的整个语句/元素正上方**——写在 JSX 属性列表中间会被判 `suppressions/unused`，写在 `useEffect` 依赖数组之前也无效。另：`files.includes` 忽略目录不能写 `/**`；`recommended` 在 2.6 要写成 `rules.preset`。
12. **拆 Rust 大文件要按行切片，不要按字符串替换**。`s.replace(长中文块)` 会因编码/转义让 `assert s.count(old)==1` 报 0；用 `lines = read().split('\n')` + 段落注释行定位 + `assert` 首尾行特征最稳。拆出来的子模块**不要写 `use super::*;`**（pedantic 的 `wildcard_imports` 直接报），要显式列 import；父模块只 `pub use` 外部真用到的条目，否则 `unused_imports` 又冒出来。另一坑：`commands.rs` 里 `LoginVerdict` / `AdminAuth` / `LocalUser` 是**定义在父模块**的，拆子模块时 import 路径必须是 `crate::commands::X`，而不是 `crate::X`。
13. **`cargo-clippy.exe %*` 会静默假报 0 warning**（见 §3.9）。`scripts/clippy90.cmd` 已改成 `cargo.exe clippy %*`。判断真假的方法：同一命令追加一个必炸的 lint（如 `-W clippy::unwrap_used` 得 108 条），能报出来才说明参数真透传了。
14. **Node 在 Windows 上 `spawnSync('.cmd')` 抛 `EINVAL`**，必须 `shell: true` 并把含空格的路径自己加引号（本仓库路径带 `+`，更要注意）。这也是 `verify.mjs` / `it-db.mjs` 里所有 cargo 调用都走 `shell: true` 的原因。
15. **`vite` 的 chokidar 会去 watch 任何新目录**：`desktop/.it-db/`（几百 MB 的 MariaDB）一落地，dev server 直接因 `EBUSY: resource busy or locked, watch '…\.it-db\cache\*.zip'` 崩掉（Windows 上尤其容易）。凡是往仓库里放「大体积非源码目录」，**同时**要加 `server.watch.ignored` 与 `.gitignore`，两处缺一不可。
16. **被 `#[path = "…"]` include 进来的文件，其内部的 `mod` 声明也要带 `#[path]`**（见 §3.11）。`tests/*_it.rs` 用 `#[path = "../src/db.rs"] mod db;` 把 `db.rs` 拉进测试 crate 之后，`db.rs` 里若写裸 `mod health;`，rustc 会去 **`tests/`** 下找 `health.rs` → `E0583`。正确写法 `#[path = "db/health.rs"] mod health;`（相对 `src/` 解析，lib 构建与测试 include 两种形态都对）。判断一个「按惯例能解析」的写法是否真的两种形态都行，用一个一次性探针 crate 实测最快，别猜。
17. **re-export 表在被 include 的测试 crate 里会报 `unused_imports`**。`pub(crate) use xxx::*;` 是对外表面，本 crate 自己并不用它，于是每个 `*_it.rs` 每个子模块报一条。加 `#[allow(unused_imports)]` 并**写明理由**，否则后人会以为可以删。
18. **模块拆分时"跨模块用到的私有助手"必须显式提升可见性**，不能靠 `pub(super)` 蒙过去：`like_pattern`（原在 users 段）被 `logs` 用、`column_exists`（原在 health 段）被 `orders` 用，都是拆完才暴露的 `E0603`。规则：**先 `grep` 每个函数的调用点，再决定它该留在哪个模块、用 `pub(crate)` 还是 `pub(super)`。**
19. **CRLF 会随按行切片传染到新文件**。原 `db.rs` 是 CRLF，切出来的子模块 `grep -c $'\r$'` 高达 517 行。切片脚本最后一步统一 `s.replace('\r\n','\n').replace('\r','\n')`；写完用 `grep -c $'\r$'` 逐文件验 0。**注意仓库的行尾并不统一**（`config.rs` / `files.rs` / `local_ip.rs` / `main.rs` / `progress.rs` 仍是 CRLF），所以「本仓库 Rust 文件都是 LF」这个假设不成立，只能逐个文件验。

20. **跨行条目不能按行切**：`process.rs` 里 `pub use review::{ ... };` 是个跨 5 行的条目，按固定行号 1–29 切「头部」时把 `pub use review::{` 这半截留在了原处、把后半截切进了根文件，于是编译报 `error: unexpected closing delimiter: }` 且行号指向另一条 `pub use`。**按行切片前必须确认每个切点都落在完整条目边界上**；遇到 `x::{` 这种左花括号在行尾的写法，要把开括号和它的 `};` 留在同一侧。
21. **`pub use` 不是越多越好**：`PhotoContext` / `ArtContext` / `EditContext` 三个结构体在 `commands/flow.rs` 里全是类型推导（`let photo = process::photo_context(...)`），没有任何地方按名字引用它们，所以放心的做法是**只 re-export 函数、不 re-export 类型**；否则每个类型都会报一条 `unused import`（lib 与 lib-test 各一次）。
22. **`#[allow]` 要跟着代码走**：`check_database` 原本整体挂 `#[allow(clippy::cast_precision_loss)]`，分段后浮点转换全集中在 `table_stats`，把 allow 留在编排函数上就变成「挂了但没生效」的噪声。同理 `too_many_lines`：`check_database` 降到 ≈50 行后必须**主动删掉**那条 allow，否则下一轮没人知道它其实已经不需要了（本轮的收益正是靠这一步兑现成 5 → 4）。
23. **`//!` 文档会同时踩两个 lint**：`/// 5. 表规模。……` 这种「序号 + 后文同一行」会被判 `doc list item without indentation`，而正文里的 `MySQL` 裸写会被判 `item in documentation is missing backticks`（`-D clippy::pedantic` 下直接 error）。修法是序号行独立成段、专有名词全部加反引号——与 §八 第 7 条（`db.rs` 的列表缩进）是同一类问题的两种表现。
24. **`#[tauri::command]` 的路径写在 `lib.rs` 的 `invoke_handler` 里，拆命令层必须同步改，否则一次性炸 22 条错**：每个命令的宏会生成 `__cmd__xxx` 与 `__tauri_command_name_xxx` 两个符号并挂到**声明时那个模块路径**下。把 `bootstrap` 从 `commands` 搬到 `commands::board` 之后，`invoke_handler` 里 `commands::bootstrap` 的两个符号都找不到 → 每条命令报 2 条 `E0433`（11 个命令 = 22 条）。改完必须复核注册总数（本轮 43 条不变），这是「命令层没漏注册」的唯一廉价证据。
25. **`use super::*` 会掩盖被搬走代码的真实依赖**：`commands.rs` 的 25 个单测原本靠 glob 白拿 `crate::process`，搬到 `commands/tests.rs` 时只补了 `crate::paths` / `crate::db` / `AppConfig` 就编译，漏掉的那一个报 11 条 `E0433: use of unresolved module or unlinked crate process`。反过来也成立：**看到 `use super::*` 就该假设这个文件的所有外部依赖都是隐式的**，搬它之前先把 `use` 显式化再搬，比搬完按报错补要快。
26. **Python 的 `Path.write_text()` 在 Windows 上会把 `\n` 翻成 `\r\n`**（见 §3.14 坑 2）。切片脚本用它落地，8 个新文件一次性全变 CRLF——而 `cat -A` 看不出差异、`cargo` 也不报错，只有 `grep -c $'\r'` 或 `read_bytes().count(b"\r")` 能发现。实测对照：`write_bytes(b"a\nb\n")` 读回不变，`write_text("a\nb\n", encoding="utf-8")` 读回 `b"a\r\nb\r\n"`。**写源码一律 `write_bytes(s.encode("utf-8"))`**，或用 `open(..., "w", newline="")`。
27. **re-export 的可见性不能超过被导出条目本身**：`art_post.rs` 里 `pub(super) fn other_label`，根文件写 `pub(super) use art_post::other_label;`，`process.rs` 的单测按 `review::other_label(…)` 调用 → `error[E0364]: other_label is private, and cannot be re-exported` + 两处 `E0603`。**必须把两层一起放宽（都改 `pub(crate)`）**，只改 re-export 那一行不管用。
28. **`#[allow(unused_imports)]` 与 `pub(crate) use` 的区别要分清**：测试专用的 re-export（`CREATE_ORDER_ROLES` / `review_roots` / `write_scan_report` / `other_label`）在非测试构建里必然「未使用」，`pub(crate)` 挡不住 `unused_imports` 警告，必须显式 allow 并**写清「只有测试在用」**；而对外真表面（`OrderIdArgs` / `AdminTokenArgs`）走 `pub use` 就不需要 allow。混用会让后来的人分不清哪个能删。
29. **切片脚本的 PART 表与拼装代码是两处，改一处必须同步另一处**：`__t19_split_files.py` 里先把「素材清单」那三行段落注释列成 `media_section` 这个 PART，后来决定不单独成文件、把 PART 删了，但拼装 `media.rs` 的那一行还在引用 `pieces["media_section"]` → `KeyError`。同类错误上一轮也犯过一次（`ROOT` 少写一层目录）。规则：**切片脚本一律先 `assert needle in body` 再拼装，断言失败不写盘**——这样出错时仓库是干净的，改脚本重跑即可，不用先回滚。

30. **`setup` 闭包抽成独立 fn 后不能返回 `Result<(), _>`**：Tauri 要求 `setup` 的闭包签名是 `Fn(&mut App) -> Result<(), Box<dyn Error>>`，把闭包体抽成 `fn setup_app(app: &mut App) -> Result<(), Box<dyn Error>>` 最直观——但 pedantic 的 `unnecessary_wraps` 会直接报 error，因为这个函数**永远返回 `Ok(())`**。两个出路：抽成 `fn setup_app(app: &mut App)`（返回 unit）然后在调用点写 `.setup(|app| { setup_app(app); Ok(()) })`，或给抽出的函数挂 `#[allow(clippy::unnecessary_wraps)]`。本轮选前者：三行适配比一条 `#[allow]` 诚实——「启动永远不失败」是设计，应该写进类型。
31. **`cargo test --all-targets` 会因为「正在运行的 app 占住 exe」而整体失败**，报 `error: failed to remove file ...target\debug\workorder-desktop.exe`（os error 5）。此时 `cargo check` / `clippy` 都能过，只有测试不行——因为它们要**重新链接** bin。本轮踩到时 `tauri dev` 正跑着（`node → tauri dev → cargo run → workorder-desktop.exe` 四层）。解法是 `taskkill /PID <app 的 pid> /T /F`（注意 `cargo run` 这个父进程不占 exe，只杀 app 即可；杀完 `cargo run` 会退出，`tauri dev` 仍活）。**别用 `cargo test --lib` 绕过**——它同样要链接 bin，一样失败；`cargo test --lib` 能过只是因为那一次 bin 已经是 0 字节的占位。
32. **用 Python 改 Rust 源码时，`write_text()` 在 Windows 会把 `\n` 翻成 `\r\n`**（同 §八 第 26 条）。T21 三次改写全部走 `P.write_bytes(s.encode("utf-8"))`，落地后 `read_bytes().count(b"\r")` 三个文件都是 0。判据不能只看 `cat`／`cargo`，它们都不报错。

33. **`#[path]` include 会把被 include 文件的单测一起拉进集成测试二进制**：`tests/media_it.rs` 的 `#[path = "../src/files.rs"] mod files;` 会连 `files/transfer.rs` 的 `mod tests` 一并编译，于是 `media_it` 从 23 涨到 32；同理 5 个 `#[path = "../src/db.rs"]` 的测试各被带进 `db/health.rs` 的 4 个。**看 `cargo test --all-targets` 的总数时必须先问「这些测试被 include 了几次」**，否则会把 23 个新断言误读成 52 个（§4.10）。
34. **测试里对 `PathBuf` 别多写一个 `&`**：`assert_eq!(std::fs::read(&src.join("v.mp4")).unwrap(), b"v")` 触发 pedantic 的 `needless_borrows_for_generic_args`（`fs::read` 收 `AsRef<Path>`，`PathBuf` 直接传即可），加了 `-D` 就是 error。同理 `use std::path::{Path, PathBuf};` 里只用 `PathBuf` 时那条 `Path` 会变成 `unused import`——两个坑本轮各踩一次。

35. **写死的公开 `const` 改名，必须连带 grep `tests/`**：把 `paths::VOLUMES`（`const`）换成 `paths::volumes()`（函数）时，仓库里 13 处 `src/` 调用点全部跟改了，但 `tests/media_it.rs:24` 那一处被漏掉，编译报 `error[E0425]: cannot find value VOLUMES in module paths`。`tests/*_it.rs` 用 `#[path]` 把源文件 include 进测试 crate，所以它们**直接把 `src` 里的 pub 条目当外部 API 用**——改名时 `grep -rn 'VOLUMES' --include=*.rs` 要连 `tests/` 一起看。反过来说：**想保证「不设环境变量时行为逐字节不变」，就要让测试覆盖到默认回落路径**，而这条恰好在 `media_it` 里，漏改反而暴露了它的重要性。

36. **用 Python 改 Rust 里带反斜杠的字面量，别手写匹配串**：`__t23_volumes.py` 第一版写 `old = 'pub const VOLUMES: &str = r"\\dabadoc";'`，被 Python 与 Rust 两层转义叠成 4 个反斜杠，`assert text.count(old) == 1` 报「期望 1 处、实际 0 处」，改到第三次才对。稳的做法是**按行定位**：`lines = text.split("\n")`，用 `next(i for i,l in enumerate(lines) if "pub const VOLUMES" in l)` 找到行号再整行替换，反斜杠只在生成新内容时用 `"\\" * 2` 拼一次。同 §八 第 12 条（拆文件按行切片），本质是同一个原则：**在转义地狱里做字符串匹配，失败是常态而不是意外**。

37. **新增一个 `tests/*.rs` 会让每个 `verify` 的 cargo test 步骤变慢，且会计入二进制数**：`accept_it` 加进来之后 `cargo test --all-targets` 从 8.4 s 涨到 33.2 s（`npm run verify` 的这一步），原因不是那 3 个验收用例慢，而是 `--test-threads=1` 下 67 个用例在 `#[tokio::test]` 里各起一次 runtime + 该二进制 include 了 8 个源文件要单独编一份。**这不是回归**，但看 `verify` 汇总时要知道那 33.2 s 花在哪：`cargo check` + `clippy` 只编一次，测试要为每个二进制各编各的。


## 九、回滚方式

仓库不是 git repo，所以回滚按文件清单来：

- **T2 部分**：改动前的 pristine 源文件备份在 `/tmp/t2_backup/src`（`diff -rq` 已验证 `local_ip.rs` / `nas_policy.rs` 逐字节未变）。**注意这是临时目录，重启即失，需长期保留请自行拷出。**
- **T9 部分**：改动前的完整三份备份同样在临时目录 —— `/tmp/t9_backup_rs`（`src-tauri/src`，524K）、`/tmp/t9_backup_tests`（`src-tauri/tests`，40K）、`/tmp/t9_backup_src`（前端 `src`，392K）。重启即失，同样需自行拷出。
- **T1 / T3 / T4 / T5**：无自动备份按文件回退，改动清单如下，逐个还原即可：
  - T1：`src-tauri/tests/{dashboard_it,db_check_it,dict_it,logs_it,perf_it}.rs`（各删 3 行）
  - T3：`src-tauri/src/commands.rs`（`video_scan_sources` / `video_scan_export` 两段 + `export_scan_report` / `write_scan_report` + 3 个单测）
  - T4：`src/screens/lazy.ts`（删文件）、`DashboardScreen.tsx`、`App.tsx`、`vite.config.ts`
  - T5：18 个 tsx + `src/styles/app.css`（20 文件）
- **T9**：`src-tauri/src/{commands.rs,process.rs,admin_order.rs}` 三个文件（拆函数 + `spawn_blocking` 薄壳，共 20 处阻塞池调用）；其余文件未动。改动前备份 `/tmp/t9_backup_rs`（`src-tauri/src` 524 K）、`/tmp/t9_backup_tests`（`src-tauri/tests` 40 K）、`/tmp/t9_backup_src`（前端 `src` 392 K）。
- **T11/T12**：备份 `/tmp/t11_backup/{src,scripts}`（392 K / 212 K，T11 开工前）、`/tmp/t12b_src`（T12 第二批开工前的 `src`）、`/tmp/t12_OPTIMIZATION.md.bak`（报告改前 337 行版）。逐文件改动清单（`diff -rq` 实测）：
  - 前端 `src` 共 **16 个**文件（与 T11 开工前的 `/tmp/t11_backup/src` 逐文件比对得出）：`App.tsx`、`main.tsx`、`components/AdminPanel.tsx`、`components/FilterBar.tsx`、`components/MediaPreviewPanel.tsx`、`components/OrderDetailDrawer.tsx`、`components/ProcessDialog.tsx`、`components/PermissionPanel.tsx`、`components/TaskPanel.tsx`、`lib/api.ts`、`lib/clientLog.ts`、`screens/DashboardScreen.tsx`、`screens/DbCheckPanel.tsx`、`screens/LogsCenter.tsx`、`screens/ReportCenter.tsx`、`screens/SettingsCenter.tsx`
  - `scripts` 共 **15 个** `.mjs`（含 54 处 `useTemplate` 自动修复、两个 ui-check 脚本的角色模型修正）
  - 配置文件：新增 `biome.json`（69 行）、改 `package.json`（3 条 script + 1 条 devDependency）、改 `.gitignore`（+2 行）
  - 环境侧：`desktop/src-tauri/src/.mimosa` 已删除（隔离副本在 `/tmp/mimosa_quarantine/src_mimosa_20261107`）
  - 整体回滚 = 用 `/tmp/t11_backup` 覆盖 `src` 与 `scripts` + 删 `biome.json` + 还原 `package.json`/`.gitignore`。
- **T13**：改动前的备份 `/tmp/t13_commands.rs.bak`（首次拆前）、`/tmp/t13_commands2.bak`（拆 maintenance 前）、`/tmp/t13_commands3.bak`（拆 session 前）、`/tmp/t13_process.rs.bak`、`/tmp/t13_lib.rs.bak`。新增文件（回滚即删）：`src-tauri/src/commands/{settings,maintenance,flow,session}.rs`、`src-tauri/src/process/review.rs`；改动文件（回滚即覆盖）：`commands.rs`、`process.rs`、`lib.rs`。
- **T14**：新增文件（回滚即删）`scripts/verify.mjs`、`scripts/it-db.mjs`、`scripts/it-seed.sql`、`desktop/.it-db/`（临时库，可整体删）；改动文件 `scripts/clippy90.cmd`（`cargo-clippy.exe %*` → `cargo.exe clippy %*`）、`vite.config.ts`（`server.watch.ignored` 加 `**/.it-db/**`）、`package.json`（+4 条 script）、`.gitignore`（+2 行）。报告改前 429 行版备份在 `/tmp/t14_OPTIMIZATION.md.bak`。
- **T15**：新增文件（回滚即删）`.github/workflows/desktop-verify.yml`（仓库根级，不在 `desktop/` 下）；不改任何已有文件。注意它本身**不改变运行行为**——没有 git repo 就没有 Actions，删掉它等于回到「无 CI 定义」的状态。
- **T17**：新增文件（回滚即删）`src-tauri/src/admin_order/{mod,create,delete,clean,inspect}.rs`（5 个）、`src-tauri/src/db/{users,logs,orders,health,settings}.rs`（5 个）共 10 个；删除文件（回滚即从备份恢复）`src-tauri/src/admin_order.rs`、`src-tauri/src/db.rs`。改动文件 **0 个**——`lib.rs` 的 `mod admin_order;` / `mod db;` 声明原样可用（目录模块与同名文件模块在 Rust 里语法一致），5 个 `tests/*_it.rs` 也一个字节都没动。备份在 `/tmp/t17_admin_order.rs.bak`（992 行）、`/tmp/t17_db.rs.bak`（1562 行）、`/tmp/t17_lib.rs.bak`（仅作对账，`diff` 已证实与现状逐字节相同）。报告改前 584 行版备份在 `/tmp/t17_OPTIMIZATION.md.bak`。
- **T18**：新增文件（回滚即删）`src-tauri/src/process/{photo,ops,art,edit,actions}.rs`（5 个）；改动文件（回滚即覆盖）`src-tauri/src/process.rs`（1472 → 440，头部声明 + 五段函数移出）、`src-tauri/src/db/health.rs`（524 → 577，`check_database` 拆成 9 个分段函数）。`lib.rs`、5 个 `tests/*_it.rs`、所有前端文件**一个字节都没动**。备份在 `/tmp/t18_process.rs.bak`（1472 行）、`/tmp/t18_health.rs.bak`（524 行）。报告改前 666 行版备份在 `/tmp/t18_OPTIMIZATION.md.bak`。
- **T19**：新增文件（回滚即删）`src-tauri/src/commands/{state,board,shell,tests}.rs`（4 个）、`src-tauri/src/files/{inventory,transfer,reject,media}.rs`（4 个）；改动文件（回滚即覆盖）`src-tauri/src/commands.rs`（1119 → 28）、`src-tauri/src/files.rs`（833 → 353）、`src-tauri/src/lib.rs`（`invoke_handler` 11 行改路径）、`src-tauri/src/commands/session.rs`（258 → 274，`LoginVerdict` / `AdminAuth` 搬入）。**5 个 `tests/*_it.rs` 与所有前端文件一个字节都没动。** 备份在 `/tmp/t19_commands.rs.bak`（1119 行）、`/tmp/t19_files.rs.bak`（833 行）、`/tmp/t19_OPTIMIZATION.md.bak`（737 行）；`lib.rs` 与 `commands/session.rs` 的改前版本可取 `/tmp/t17_lib.rs.bak` 与 T17 时点的 `commands/session.rs`（258 行版，未单独备份，如需回滚该文件需手工把 `LoginVerdict` / `AdminAuth` 两个结构体搬回 `commands.rs` 并恢复 `use crate::commands::{AdminAuth, AppState, LoginVerdict};`）。
- **T20**：新增文件（回滚即删）`src-tauri/src/commands/maintenance/{create,disk,media,scan,permission}.rs`（5 个）、`src-tauri/src/process/review/{video,video_post,art_post}.rs`（3 个）；改动文件（回滚即覆盖）`src-tauri/src/commands/maintenance.rs`（747 → 30）、`src-tauri/src/process/review.rs`（637 → 23）、`src-tauri/src/lib.rs`（`invoke_handler` 里 13 行注册路径改到三层）。`process.rs`、6 个 `tests/*_it.rs`、所有前端文件**一个字节都没动**。备份在 `/tmp/t20_maintenance.rs.bak`（747 行）、`/tmp/t20_review.rs.bak`（637 行）、`/tmp/t20_OPTIMIZATION.md.bak`（818 行）。`lib.rs` 的改前版本取 `/tmp/t17_lib.rs.bak`（`invoke_handler` 部分与 T19 后一致，差异只有那 13 行路径，可照 §3.14 的对照表手工改回）。
- **T21**：**不改文件结构**——新增 0 个文件、删除 0 个文件，只改 3 个已有文件（`src-tauri/src/lib.rs` 164 → 175、`src-tauri/src/media_server.rs` 427 → 513、`src-tauri/src/admin_order/create.rs` 326 → 338）。回滚即从备份覆盖：`/tmp/t21_lib.rs.bak`（164 行）、`/tmp/t21_media_server.rs.bak`（427 行）、`/tmp/t21_create.rs.bak`（326 行）。**注意 `lib.rs` 的备份是 T20 后版本（含 13 条三层注册路径），不是 T19 前的**，覆盖后注册总数仍应是 43 条。报告改前 908 行版备份在 `/tmp/t21_OPTIMIZATION.md.bak`。
- **T22**：不改文件结构（新增 0、删除 0），只改 4 个文件：`src-tauri/src/db/health.rs`（文件末尾追加 `#[cfg(test)] mod tests` 4 个）、`src-tauri/src/admin_order/mod.rs`（`mod tests` 内追加 10 个，231 → 399）、`src-tauri/src/files/transfer.rs`（文件末尾追加 `mod tests` 9 个，241 → 421）、`src-tauri/src/admin_order/create.rs`（只把 `move_path` / `rollback_moves` / `product_pair` 三个 `fn` 改成 `pub(super) fn`，338 行不变）。回滚 = 删掉这三处 `mod tests` 并把三个 `pub(super)` 改回 `fn`；备份 `/tmp/t22_create.rs.bak`（338）、`/tmp/t22_transfer.rs.bak`（241），报告改前 962 行版 `/tmp/t22_OPTIMIZATION.md.bak`。**`db/health.rs` 与 `admin_order/mod.rs` 没有单独备份**——新增内容都在文件末尾，删掉 `mod tests` 即可回到 T21 状态。
- **T23**：**改 10 个文件、新增 1 个文件、删除 0 个**。新增（回滚即删）`src-tauri/tests/accept_it.rs`（343 行）。改动（回滚即覆盖）：`src-tauri/src/paths.rs`（`const VOLUMES` → `DEFAULT_VOLUMES` + `volumes()` + `volumes_str()`，498 行）、`src-tauri/src/permissions.rs`（4 个硬编码根 → `*_LEAF` + `sub_share` + `probe_roots`，340 行）、`src-tauri/src/video_scan.rs`（两处 `PathBuf::from(paths::VOLUMES)` → `paths::volumes()`，454 行）、`src-tauri/src/commands/shell.rs`（171 行，`raw_root` 一行 + 删掉 `use std::path::PathBuf`）、`src-tauri/src/commands/maintenance/media.rs`（`normalize_nas_path` 两处 `volumes_str()`，260 行）、`src-tauri/src/admin_order/delete.rs`（145 行，六行 `target.exists()` 重探 + 注释）、`src-tauri/src/admin_order/create.rs`（`move_path` 的 `pub(super)` → `pub(crate)`，338 行不变）、`src-tauri/src/admin_order/mod.rs`（+1 条 `#[allow(unused_imports)] pub(crate) use create::move_path;`，404 行）、`src-tauri/tests/media_it.rs`（`Path::new(paths::VOLUMES).join` → `paths::volumes().join`，85 行）、`scripts/it-db.mjs`（`--accept` 模式，290 → 319 行）。**T23 没有为这 10 个文件逐个做改动前备份**（这是它的一个流程缺陷，与前几轮不同）——回滚只能按 §3.17 / §4.11 的逐条描述反做：`paths.rs` 删掉 `volumes()` / `volumes_str()` / `VOLUME_ROOT` 三件套、把 `DEFAULT_VOLUMES` 改回 `VOLUMES`，13 处调用点改回 `PathBuf::from(paths::VOLUMES)`（`permissions.rs` 里是 `VOLUMES.to_string()` 与 `target.path == VOLUMES`），`delete.rs` 删掉六行 `target.exists()` 重探。改动后的状态已整体快照到 `/tmp/t23_after/`（11 个文件），可用 `diff` 逐条对照。报告改前 1019 行版备份在 `/tmp/t23_OPTIMIZATION.md.bak`（154354 字节）。
- **行尾注意**：T20 落地时 `commands/maintenance.rs`、`process/review.rs`、`lib.rs` 与 8 个新文件一度被 Python 写成 CRLF（见 §八 第 27 条），随后统一改成 LF；这 11 个文件现在 `CR=0`。仓库另有 4 个历史 CRLF 文件（`config.rs` / `local_ip.rs` / `progress.rs` / `main.rs`）本轮未触碰。
- **整体回滚**：删除 `desktop/` 目录即回到 Python 版原状（与 `README.md` 第八章一致，Python 侧 `src/`、`main.py`、`requirements.txt` 全程未改动）。

## 十、已知限制（与 README 第七章保持一致）

> 本轮（T11–T26）新增限制：① Biome 只开 lint、**不开 formatter**，所以代码风格仍无自动统一（刻意，避免大范围重排）；② `.mimosa` 只清了源码目录那一份，其余三处运行期状态目录仍在（已进 `.gitignore`）；③ 关键 5 个 UI 脚本已收进 `npm run test:ui`（自带 `scripts/ui-verify.*` 与 1421 端口，不再依赖 `.mimosa`）；其余手动脚本仍默认指向 `.mimosa/session-ui-20261108` 入口，`npm run dev` 起的服务打不到默认 URL（`perf-guard`/`verify --with-perf` 用 `localhost:1420`）；④ `perf:guard` 已可配浏览器（`PERF_BROWSER=bundle` 用 playwright 自带 chromium），默认仍取本机 msedge；⑤ **真库集成测试用的是 MariaDB 11.4.5 而非生产用 MySQL 8**，SQL 均为通用语法，但字符集排序、`information_schema` 大整数解码这类边角差异未在生产版本上复核；⑥ 首次跑 `test:db:it` 需联网下载 ~90 MB 的 MariaDB zip（缓存后不再下载）；⑦ **CI 只是写好了定义，从未真正跑过**（仓库不是 git repo，没有 GitHub Actions 可执行），`static` / `full` / `perf` 三个 job 的 step 顺序、`vswhere` 解析、runner 上的 `npm ci` 缓存命中都还是「按文档推演」而非实测；⑧ **T17 的拆分是纯物理搬移，没有新增任何测试**，它的正确性只由「拆前拆后都是 283 passed / clippy 0」背书，而其中与真实素材盘相关的迁移/删除/清理链路本来就只在临时目录单测里验证过——拆分既没提高也没降低这些链路的可信度（详见 §4.5）；⑨ **T18 同样没有新增测试**，`check_database` 拆出的 9 个分段函数全部要连库才有意义，覆盖仍由 `tests/db_check_it.rs`（24 passed，含 4 项修复的幂等二次调用）承担，拆分前后它都绿（详见 §4.6）；⑩ **`cargo fmt --check` 从来没通过过**（全仓库 409 处 `Diff in`，涉及 31 个 `.rs`，连 T17/T18 没碰过的 `notify.rs` / `paths.rs` / `permissions.rs` 也在里面），说明本项目只把 clippy pedantic 当红线、没有把 rustfmt 纳入门禁；T18 新切出的 5 个文件沿用了原文件的排版（超 100 列的长 `format!` 与窄换行），**没有为此单独跑 `cargo fmt`**——一旦有人真的开启格式化门禁，会一次性产生跨 31 个文件的 diff；⑪ **T19 对 `files.rs` 不是纯物理搬移**：`transfer_with_progress` 的 116 行循环体重写成了 `transfer_item` + `match`，语义等价只由既有的 9 个临时目录单测背书，且没有新增任何断言（详见 §4.7）；⑫ **T20 拆的正是「最不该靠盲拆」的两块**：`commands/maintenance/disk.rs` 的六条命令会真删素材盘文件、`create.rs` 的 `order_update` 会迁移目录，两者此前都只在临时目录单测与桩环境验证过（详见 §4.8）；拆分没有新增任何断言，也没有让这些链路更可信；⑬ **T21 把 `too_many_lines` 豁免清到 0，但三处可信度不同**：`media_server.rs` 的 `handle_connection` 是重写且有 2 个单测（含真起 `127.0.0.1:0` 服务器比 200/206/416）托底，`lib.rs` 的 `run` 与 `admin_order/create.rs` 的 `migrate_paths` 是纯搬移、没有新增断言（`migrate_paths` 的覆盖完全来自 `admin_order/mod.rs` 的 14 个临时目录测试，真实 `\\dabadoc` 上的整目录迁移仍未实跑，详见 §4.9）；⑭ **T22 补的 23 个测试全在「纯逻辑正常路径」上**：`FixKind` 不碰 IO，`move_path` / `rollback_moves` / `product_pair` / `transfer_item` 全部在同一块盘的临时目录里跑，所以跨卷 `rename` 失败后退化成「复制 + 删源」的那条回退分支至今**一次都没被执行过**，`migrate_paths` 在真实 `\\dabadoc` 上的清单生成与 `commands/maintenance/disk.rs` 六条真删盘命令也没有新断言；没有一个是「出错之后仍安全」的测试（详见 §4.10）。⑮ **T23 的验收工单跑在 `desktop/.accept-vol` 与临时 MariaDB 上**，规模是 1 张工单 / 24 条模板路径 / 8 个待清理文件，**比真实场景小几个数量级**：两个人同时删同一张工的并发、网络盘中途断连、单目录上万文件的递归、超过 260 字符的长路径，这四类在 T23 收尾时仍未覆盖（T24 已补其中三类的缩小版，见 §3.18）；`WMS_VOLUMES` 是新增的运行时开关，生产环境不设它时行为与改动前逐字节相同（已在 `tests/media_it.rs` 与验收用例里两边都验证过默认回落路径）；另外验收用例的 `enabled()` 是两道闸（`WMS_DB_IT=1 && WMS_ACCEPT=1`），`accept_root()` 还会硬校验盘根不含 `dabadoc`——但这三道保护本身**没有测试**（测「保护失效时会不会删客户素材」需要一份真实素材盘副本，不在本轮范围）。⑯ **T24 把「长路径」从风险清单里划掉了**：临时探针实测 452 字符深路径的 `create_dir_all` / `write` / `metadata` / `read_dir` 全部成功——Rust std 的 Windows 后端会自动补 `\\?\`，项目里所有走 `std::fs` 的扫描/复制/删除天然支持长路径，**不需要改代码**；仍未验证的是 WebView 与 asset 协议对超长 URL 的处理。T24 覆盖到的边界是「同进程双线程并发删除」「操作开始前盘根不可达」「2000 文件 + 30 层深路径」；**未覆盖**：操作中途断连（半复制的文件不会自动清理）、跨机器并发、真实单目录上万文件、以及真实 `\\dabadoc` 上的任何写操作。


- 第四期的**删除 / 清理 / 路径迁移只在临时目录单测与桩环境验证**，从未对真实素材盘 `\\dabadoc` 执行删除。首次上线建议先拿一张废弃测试工单走完「新建 → 编辑（改名触发迁移）→ 路径检查 → 清理视频源 → 删除」全流程。
- 办理工单的**写入与文件搬运链路**只在单测与桩环境验证（文件层 8 个临时目录单测），真实 `\\dabadoc` 上的搬运未实跑。
- 系统设置的**角色 / 部门 / 用户增删改**在开发库外尚未实跑（会直接改生产表）。
- 日志中心与设置页依赖管理员会话；刷新页面会回到登录页（会话令牌在 Rust 内存中保留，可用 `resume_admin` 认领）。
- 本轮**未连生产 MySQL**（`DB_HOST` 默认的 192.168.0.54 全程未连接）。集成测试已用 T14 的临时 MariaDB 真跑过一遍（T24 后是 404 passed / 0 failed，其中 `accept_it` 的 69 个把素材盘也换成了临时目录），但**跑的是夹具数据、不是生产数据**；真实数据下的分页边界、脏 order_id、字符集乱码等场景仍未覆盖。
- 真库集成测试跑在 **MariaDB 11.4.5**（便携版），生产是 MySQL 8；`information_schema` 的 `CAST(... AS SIGNED)` 已按兼容写法处理，但两版在 `ONLY_FULL_GROUP_BY`、`TIMESTAMP` 默认值、`utf8mb4_0900_ai_ci` 与 `utf8mb4_unicode_ci` 排序上的差异未逐一复核。
