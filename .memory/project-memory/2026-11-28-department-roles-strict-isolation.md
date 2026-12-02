---
title: Department roles in user role queries with strict selected-role isolation
created_at: 2026-11-28 17
updated_at: 2026-11-28 17
decision_policy: verify_before_decision
scope: 1flowbase/api + 1flowbase/web
---

# 背景与决策

- **谁在做什么**：在 `1flowbase` `dev` 分支（Single Issue）推进“部门角色纳入用户角色查询并采用严格选中角色隔离语义”修复。
- **为什么这样做**：此前 `effective_roles.rs` 仅在权限计算时将部门角色叠加到激活角色，但 `load_bound_roles`、`resolve_actor_role`、`available_roles`、`/me`、`switch-role`、PAT、`workflow_credentials` 等角色查询均只读 `user_role_bindings`，导致组织中绑定部门 `admin` 后，用户角色仍只显示 `member`（普通成员），且无直接角色时部门权限不生效。
- **用户已确认方向（2026-11-28 17）**：
  1. **平衡方向（Single Issue）**：后端建立统一的工作区有效角色集合 $R_{\text{eff}}(u,w) = R_{\text{direct}}(u,w) \cup R_{\text{dept}}(u,w)$，读写分离（`user_role_bindings` 保持纯直接角色，绝不把部门角色写回直接绑定）；
  2. **严格隔离语义**：权限计算（`effective_role_ids`）只生效当前选中的 `active_role_code`（验证该角色属于 $R_{\text{eff}}(u,w)$ 即可），切换角色时严格隔离各角色接口权限，不再把未选中的部门角色自动叠加到其他角色上。
- **验收与停止边界**：部门赋予的角色在 `/session`、`available_roles`、`switch-role`、`/me`、PAT、`workflow_credentials`、`MCP OAuth` 印记、角色删除引用保护与成员查询中一致生效且可逆撤销；不修改 `7600` 端口观察样本，不做无关重构。
