// new：仅供离线 UI 回归与临时 harness；不得导入生产入口。
// 自包含函数可直接交给 Playwright addInitScript，浏览器入口也调用同一实现。
export function installUiFixture(options = {}) {
  if (window.__WMS_UI_FIXTURE__) return;
  if (window.__TAURI_INTERNALS__) throw new Error("拒绝覆盖真实或未知 Tauri 桥");
  if (!["localhost", "127.0.0.1", "[::1]"].includes(location.hostname)) {
    throw new Error("离线 fixture 仅允许回环地址");
  }
  const query = new URLSearchParams(location.search);
  const config = {
    readonly: query.get("readonly") !== "0",
    known: query.get("known") !== "0",
    roles: (query.get("roles") || "采购,摄影,运营,销售,视频后期审核,美工后期审批").split(","),
    clock: query.get("clock") || "2030-06-15T12:00:00",
    ...options,
  };
  if (!Array.isArray(config.roles) || !config.roles.length) throw new Error("roles 必须为非空数组");
  if (typeof config.readonly !== "boolean" || typeof config.known !== "boolean") throw new Error("readonly/known 必须为布尔值");
  const NativeDate = Date;
  const fixed = new NativeDate(config.clock).getTime();
  if (!Number.isFinite(fixed)) throw new Error("clock 必须为有效 ISO 日期时间");
  window.Date = new Proxy(NativeDate, {
    construct(target, args) { return Reflect.construct(target, args.length ? args : [fixed]); },
    apply() { return new NativeDate(fixed).toString(); },
    get(target, key) { return key === "now" ? () => fixed : Reflect.get(target, key); },
  });
  const copy = (value) => value === undefined ? undefined : structuredClone(value);
  const fmt = (date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  const today = fmt(new Date());
  const timestamp = `${today} 10:00:00`;
  const departments = ["01标签机械", "02标签材料"];
  const roles = ["采购", "摄影", "美工", "剪辑", "运营", "销售", "视频审核", "视频后期审核", "美工后期审批"];
  if (config.roles.some((role) => !roles.includes(role))) throw new Error("roles 包含未知角色");
  const users = [
    { id: 2, ip: "192.0.2.10", name: "模拟采购员", role: config.roles.join(","), department: departments.join(",") },
    { id: 3, ip: "192.0.2.11", name: "模拟运营员", role: "运营,销售", department: departments[0] },
  ];
  const names = ["模拟热敏标签纸", "模拟定制防水不干胶铜版纸标签大规格5000张每卷（长名称边界）", "模拟PET哑银龙复合膜高强度工业标签", "模拟短名"];
  const makeOrder = (id, index = 0) => ({
    id, department: departments[index % 2], model: `MOCK-${index}`, name: `${names[index % names.length]} #${index}`,
    creator: index % 2 ? "模拟运营员" : "模拟采购员", requester: "模拟需求人", type: null,
    status: index % 2 ? "待上架" : "拍摄中", art_status: null, created_at: timestamp,
    project_type: "模拟样品", project_content: "模拟拍摄", project_type_id: 1, project_content_id: 1,
    remarks: "仅模拟数据，不连接数据库或素材盘", art_start_time: null, art_end_time: null,
    edit_start_time: null, edit_end_time: null, art_progress: "美工已完成", edit_progress: "剪辑进行中",
  });
  const orders = Array.from({ length: 20 }, (_, i) => makeOrder(String(9100000000 + i), i));
  const visibleIds = orders.map((row) => row.id);
  const prior = new Date();
  prior.setDate(0);
  orders.push({ ...makeOrder("9199999998"), name: "模拟上月排除项", created_at: `${fmt(prior)} 10:00:00` });
  const future = new Date();
  future.setMonth(future.getMonth() + 1, 1);
  orders.push({ ...makeOrder("9199999999"), name: "模拟未来排除项", created_at: `${fmt(future)} 10:00:00` });
  const logs = Array.from({ length: 12 }, (_, i) => ({
    role: "采购", user_name: "模拟采购员", action_type: "模拟上传素材", timestamp,
    details: `工单ID=${visibleIds[0]}, 说明=模拟离线回归记录${i}，不访问数据库或素材盘`, ip_address: "192.0.2.10",
  }));
  const calls = [];
  const blocked = [];
  const pending = new Map();
  const saveQueue = [];
  let admin = false;
  let sequence = 0;
  const validSave = (mode) => {
    if (!["success", "fail", "fail-long", "false", "defer"].includes(mode)) throw new Error("未知保存模式");
    return mode;
  };
  if (options.save || query.get("save")) saveQueue.push(validSave(options.save || query.get("save")));
  const fail = (message) => { throw new Error(`[UI_FIXTURE] ${message}`); };
  const requireAdmin = (args) => {
    if (!admin || args?.adminToken !== 7) fail("缺少模拟管理员授权");
  };
  const getOrder = (id) => orders.find((row) => row.id === id) || fail(`工单不存在：${id}`);
  const stock = (label) => ({ label, path: `\\\\ui-fixture.invalid\\模拟素材\\${label}`, exists: true, image_count: 3, video_count: 1, other_count: 0 });
  const action = (key, label, needs_files, enabled = true) => ({ key, label, needs_files, enabled, reason: enabled ? null : "模拟前置状态不满足" });
  const actionsFor = (row, role) => {
    if (["采购", "摄影"].includes(role)) return [action("photo_upload", "上传素材", true), action("photo_distribute_image", "分发图片", true), action("photo_distribute_video", "分发视频", true)];
    if (role === "运营") return [action("ops_claim", "领取素材", true), action("ops_add_product", "添加产品信息并上架", false, row.status === "待上架")];
    if (role === "销售") return [action("sales_claim", "领取素材", true)];
    return [];
  };
  const saveUser = (args, outcome) => {
    if (outcome === "fail") fail("模拟保存失败");
    if (outcome === "fail-long") fail(`模拟保存失败：${"这是离线长错误提示，用于验证低高度窗口中的错误换行、滚动和重试按钮可达。".repeat(16)}`);
    if (outcome === "false") return false;
    const { id, ip, name, role, department } = args;
    if (!ip || !name) fail("模拟用户姓名及 IP 必填");
    if (id != null && !users.some((user) => user.id === id)) return false;
    const record = { id: id ?? Math.max(...users.map((user) => user.id)) + 1, ip, name, role, department };
    const index = users.findIndex((user) => user.id === record.id);
    if (index >= 0) users[index] = record; else users.push(record);
    return true;
  };
  const handle = async (cmd, args, entry) => {
    const a = args?.args;
    switch (cmd) {
      case "bootstrap": return { app_version: "模拟离线 UI", db_connected: true, db_error: null,
        local_ip: config.known ? "192.0.2.10" : "192.0.2.250", roles, departments, users,
        admin_configured: true, latest_version: null, db_name: "模拟内存库", db_host: "ui-fixture.invalid" };
      case "client_log": return null;
      case "version_gate": return { current: "模拟离线 UI", latest: null, expired: false };
      case "admin_login":
        admin = args?.payload?.adminPw === "demo";
        return admin ? { ok: true, error: null, token: 7 } : { ok: false, error: "密码错误（模拟）", token: null };
      case "admin_logout": admin = false; return null;
      case "resume_admin": return { ok: admin && args.token === 7, error: admin ? null : "模拟会话已失效", token: admin ? 7 : null };
      case "work_orders":
        if (!Array.isArray(args?.departments)) fail("work_orders 缺少 departments 数组");
        return orders.filter((row) => args.departments.includes(row.department));
      case "recent_logs": return logs.filter((row) => !args.userName || row.user_name === args.userName).slice(0, args.limit);
      case "work_order_detail": {
        const row = orders.find((each) => each.id === args?.orderId);
        if (!row) return null;
        const { art_progress, edit_progress, ...order } = row;
        return { order, logs, art_progress, edit_progress };
      }
      case "nas_readonly_status": return config.readonly;
      case "file_tasks": return [];
      case "order_dictionaries": return { project_types: ["模拟样品"], project_contents: ["模拟拍摄"] };
      case "order_create": {
        if (!["采购", "运营", "销售", "管理员"].includes(a?.role)) fail("模拟创建角色不允许");
        if (a.role === "管理员" && !admin) fail("模拟管理员未登录");
        if (!a.id || !a.name || !a.model || !a.creator || !departments.includes(a.department)) fail("模拟工单字段不完整");
        if (orders.some((row) => row.id === a.id)) fail("模拟工单 ID 重复");
        const { role, userName, ip, ...form } = a;
        orders.unshift({ ...makeOrder(a.id), ...form });
        return { order_id: a.id, remote_error: null };
      }
      case "order_update": {
        requireAdmin(a);
        if (config.readonly) fail("只读策略禁止模拟目录迁移");
        const { adminToken, ...form } = a;
        Object.assign(getOrder(a.id), form);
        return { order_id: a.id, migrated: [], skipped: [], failures: [], new_product_path: null };
      }
      case "process_context": {
        const row = getOrder(a?.orderId);
        if (!config.roles.includes(a.role)) fail("模拟办理角色不属于该用户");
        const photo = ["摄影", "采购"].includes(a.role) ? {
          photographers: ["模拟采购员"], uploads: Array.from({ length: 24 }, (_, i) => stock(`模拟素材目录${i}`)),
          dist_image: stock("模拟分发图片"), dist_video: stock("模拟分发视频"), video_review_enabled: true,
        } : undefined;
        return { order: { id: row.id, department: row.department, model: row.model, name: row.name,
          status: row.status, art_status: row.art_status, edit_product_path: null, version: 1 },
          role: a.role, role_context: photo ? { photo } : { src: stock("模拟待领取") }, actions: actionsFor(row, a.role) };
      }
      case "process_order": {
        const row = getOrder(a?.orderId);
        if (!config.roles.includes(a.role)) fail("模拟办理角色不允许");
        const target = actionsFor(row, a.role).find((item) => item.key === a.action);
        if (!target?.enabled || (config.readonly && target.needs_files)) fail("模拟办理动作不可用");
        if (a.action === "photo_upload" && !a.photographer) fail("缺少模拟摄影师");
        if (a.action === "ops_add_product" && !a.text?.trim()) fail("缺少模拟产品标题");
        row.status = a.action === "ops_add_product" ? "已上架" : a.action.endsWith("claim") ? "待上架" : "视频审核中";
        logs.unshift({ role: a.role, user_name: a.userName, action_type: target.label, details: `工单ID=${row.id}, 说明=模拟办理成功`, timestamp, ip_address: a.ip });
        return { ok: true, order_id: row.id, new_status: row.status, new_art_status: row.art_status,
          message: "模拟办理成功", trace: { action_type: target.label, details: "仅内存更新" }, notes: ["模拟数据，无真实写入"] };
      }
      case "order_path_check":
        requireAdmin(a); getOrder(a.orderId);
        return [{ label: "模拟只读路径", path: stock("模拟检查").path, status: "正常", exists: true,
          file_count: 4, last_modified: timestamp, empty_dirs: 0, garbage: [], garbage_bytes: 0,
          valid_files: 4, recommend_clean: false, note: "模拟返回，未访问 NAS" }];
      case "path_permission_check":
        requireAdmin(a);
        return { share_reachable: true, targets: 1, results: [{ label: "模拟权限", path: stock("模拟权限").path,
          need_write: false, exists: true, readable: true, writable: false, status: "模拟只读" }] };
      case "settings_snapshot":
        requireAdmin(a);
        return { roles, departments, users: users.filter((user) => Object.entries(a.filter || {}).every(([key, value]) => !value || String(user[key]).includes(value))) };
      case "settings_save_user": {
        requireAdmin(a);
        const mode = saveQueue.shift() || "success";
        if (mode !== "defer") return saveUser(a, mode);
        return new Promise((resolve, reject) => pending.set(entry.id, { args: copy(a), resolve, reject }));
      }
      case "log_facets": return { roles, action_types: [...new Set(logs.map((row) => row.action_type))], user_names: users.map((user) => user.name) };
      case "log_page": {
        requireAdmin(a);
        const f = a.filter || {};
        const filtered = logs.filter((row) => (!f.role || row.role === f.role) && (!f.user_name || row.user_name === f.user_name)
          && (!f.actionType || row.action_type === f.actionType) && (!f.ip || row.ip_address.includes(f.ip))
          && (!f.startTime || row.timestamp >= f.startTime) && (!f.endTime || row.timestamp <= f.endTime));
        return { rows: filtered.slice(a.offset, a.offset + a.limit), hasMore: filtered.length > a.offset + a.limit };
      }
      case "report_overview": {
        const scope = args.scope;
        const rows = orders.filter((row) => scope.departments.includes(row.department) && row.created_at.slice(0, 10) >= scope.start && row.created_at.slice(0, 10) <= scope.end);
        const count = (key) => [...new Set(rows.map((row) => key(row)))].map((label) => ({ label,
          count: rows.filter((row) => key(row) === label).length, percent: rows.length ? rows.filter((row) => key(row) === label).length / rows.length * 100 : 0 }));
        return { scope, totals: { total: rows.length, by_department: count((row) => row.department), by_status: count((row) => row.status), by_month: count((row) => row.created_at.slice(0, 7)) }, stages: [], people: [] };
      }
      case "video_scan_sources":
        requireAdmin(a);
        return { root: stock("模拟视频源").path, items: [], no_backup_count: 0, total_files: 0, total_bytes: 0, skipped: [] };
      case "review_media_files": return { dirs: [], files: [], truncated: false };
      default:
        entry.unexpected = true;
        fail(`未实现命令：${cmd}（不会转发真实桥）`);
    }
  };
  const invoke = async (cmd, args = {}) => {
    const entry = { id: ++sequence, cmd, args: copy(args), status: "pending" };
    calls.push(entry);
    try {
      const result = copy(await handle(cmd, args, entry));
      entry.status = "resolved";
      entry.result = copy(result);
      return result;
    } catch (error) {
      entry.status = "rejected";
      entry.error = String(error.message || error);
      throw error;
    }
  };
  // 只放行本地静态模块；XHR/fetch 即使绕过 API 客户端也不能访问业务后端。
  const allow = (value, method = "GET") => {
    const url = new URL(value, location.href);
    return method.toUpperCase() === "GET" && url.origin === location.origin
      && (url.pathname === location.pathname || /^\/(?:src|components|styles|utils|hooks|node_modules|scripts)\//.test(url.pathname)
        || url.pathname.startsWith("/@") || url.pathname.startsWith("/.mimosa/session-ui-20261108/"));
  };
  const deny = (kind, url) => { blocked.push({ kind, url: String(url) }); throw new Error("[UI_FIXTURE] 已阻断真实网络访问"); };
  const realFetch = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const url = input instanceof Request ? input.url : String(input);
    const method = init?.method || (input instanceof Request ? input.method : "GET");
    if (!allow(url, method)) {
      try { deny("fetch", url); } catch (error) { return Promise.reject(error); }
    }
    return realFetch(input, init);
  };
  const xhrOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(method, url, ...rest) {
    if (!allow(String(url), method)) deny("xhr", url);
    return xhrOpen.call(this, method, url, ...rest);
  };
  const RealSocket = window.WebSocket;
  window.WebSocket = new Proxy(RealSocket, { construct(target, args) {
    const url = new URL(args[0], location.href);
    if (!["ws:", "wss:"].includes(url.protocol) || url.hostname !== location.hostname || url.port !== location.port) deny("websocket", url);
    return Reflect.construct(target, args);
  } });
  window.open = (url) => { deny("window.open", url); };
  navigator.sendBeacon = (url) => { deny("beacon", url); };
  window.addEventListener("securitypolicyviolation", (event) => {
    blocked.push({ kind: "csp", url: event.blockedURI, directive: event.violatedDirective });
  });
  const api = Object.freeze({
    simulated: true,
    snapshot: () => copy({ config, today, visibleIds, orders, users, logs, calls, blocked, pendingSaves: [...pending.keys()] }),
    queueSave: (...modes) => { saveQueue.push(...modes.map(validSave)); },
    settleSave: (id, outcome = "success") => {
      validSave(outcome);
      if (outcome === "defer") fail("不能以 defer 完成请求");
      const item = pending.get(id);
      if (!item) fail(`没有挂起的保存：${id}`);
      pending.delete(id);
      try { item.resolve(saveUser(item.args, outcome)); } catch (error) { item.reject(error); }
    },
  });
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: Object.freeze({ invoke }), configurable: false, writable: false });
  Object.defineProperty(window, "__WMS_UI_FIXTURE__", { value: api, configurable: false, writable: false });
}
