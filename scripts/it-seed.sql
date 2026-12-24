-- 集成测试夹具：让 `*_it.rs` 在真实 MySQL 上跑起来的最小数据集。
--
-- 用途：`npm run test:db:it` 会先建库、跑 migrations，再灌入本文件，
-- 最后执行 5 个集成测试二进制。**只在临时库上跑，不碰任何真实环境。**
--
-- 幂等：先 DELETE 再 INSERT，可重复执行。

SET NAMES utf8mb4;

-- 注：logs.order_id 这一列由 it-db.mjs 在跑 002 迁移前补齐（基线快照缺列），
-- 本文件只负责数据，不再重复建列。

-- 清空（外键顺序：logs/orders 先删，字典表后删）
DELETE FROM mcs_by_takuya_logs;
DELETE FROM mcs_by_takuya_work_orders;
DELETE FROM mcs_by_takuya_type_contents;
DELETE FROM mcs_by_takuya_users;
DELETE FROM mcs_by_takuya_project_types;
DELETE FROM mcs_by_takuya_project_contents;
DELETE FROM mcs_by_takuya_roles;
DELETE FROM mcs_by_takuya_departments;
DELETE FROM mcs_by_takuya_versions;

-- 产线与角色字典
INSERT INTO mcs_by_takuya_departments (id, name) VALUES
  (1, '01摄影部'), (2, '02图像部'), (3, '03运营部'), (4, '04销售部');

INSERT INTO mcs_by_takuya_roles (id, name) VALUES
  (1, '采购'), (2, '运营'), (3, '销售'), (4, '摄影'), (5, '美工'), (6, '视频'), (7, '管理员');

-- 项目类型 / 项目内容 / 级联关系（dict_it 断言三者非空）
INSERT INTO mcs_by_takuya_project_types (id, name) VALUES
  (1, '详情页'), (2, '主图'), (3, '短视频');

INSERT INTO mcs_by_takuya_project_contents (id, name) VALUES
  (1, '产品实拍'), (2, '场景渲染'), (3, '模特展示');

INSERT INTO mcs_by_takuya_type_contents (type_id, content_id) VALUES
  (1, 1), (1, 2), (2, 3), (3, 1);

-- 用户：角色非空、IP 唯一（check_database 的两条一致性断言）
INSERT INTO mcs_by_takuya_users (ip, name, role, department) VALUES
  ('192.168.1.11', '张三', '采购', '04销售部'),
  ('192.168.1.12', '李四', '摄影', '01摄影部'),
  ('192.168.1.13', '王五', '美工', '02图像部'),
  ('192.168.1.14', '赵六', '运营', '03运营部');

-- 版本号（启动页版本闸门与 db_check 都要读）
INSERT INTO mcs_by_takuya_versions (id, version) VALUES (1, '2.1.0');

-- 工单：三张，产线都在上面的字典里（避免 orphan 告警）
INSERT INTO mcs_by_takuya_work_orders
  (id, department_id, model, name, creator, requester, type, status, art_status,
   project_type_id, project_content_id, remarks)
VALUES
  ('WO-2026-001', 1, 'A100', '实拍详情页', '张三', '赵六', '详情页', 'pending', NULL, 1, 1, '首批样例'),
  ('WO-2026-002', 2, 'B200', '场景主图',   '张三', '赵六', '主图',   'pending', NULL, 2, 3, ''),
  ('WO-2026-003', 3, 'C300', '短视频素材', '张三', '赵六', '短视频', 'pending', NULL, 3, 1, '');

-- 日志：带 order_id，且每条都有 user_name（logs_it 取首条非空用户名做过滤断言）
INSERT INTO mcs_by_takuya_logs (order_id, role, action, action_type, details, ip_address, user_name) VALUES
  ('WO-2026-001', '采购', '创建工单', '创建工单', '工单ID=WO-2026-001 创建', '192.168.1.11', '张三'),
  ('WO-2026-001', '摄影', '上传素材', '摄影上传', '工单ID=WO-2026-001 上传 3 个文件', '192.168.1.12', '李四'),
  ('WO-2026-002', '美工', '领取工单', '美工领取', '工单ID=WO-2026-002 领取', '192.168.1.13', '王五'),
  ('WO-2026-003', '运营', '分发视频', '视频分发', '工单ID=WO-2026-003 分发', '192.168.1.14', '赵六');
