-- 审计日志表：管理员登录、设置写、删除/清理等敏感操作单独记账，
-- 不再混在工单日志（mcs_by_takuya_logs）里。
-- 应用顺序：在现有库上执行本文件即可（幂等）。

CREATE TABLE IF NOT EXISTS `mcs_by_takuya_audit` (
  `id` int(11) NOT NULL AUTO_INCREMENT COMMENT '审计ID',
  `action` varchar(64) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL COMMENT '动作（admin_login_ok / settings_save_user / order_delete ...）',
  `detail` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL COMMENT '细节（不含敏感值）',
  `ip_address` varchar(45) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL DEFAULT '' COMMENT '来源IP',
  `created_at` timestamp NOT NULL DEFAULT CURRENT_TIMESTAMP COMMENT '发生时间',
  PRIMARY KEY (`id`) USING BTREE,
  KEY `idx_action` (`action`),
  KEY `idx_created` (`created_at`)
) ENGINE = InnoDB CHARACTER SET = utf8mb4 COLLATE = utf8mb4_unicode_ci ROW_FORMAT = COMPACT COMMENT='审计日志';
