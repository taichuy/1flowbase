---
memory_type: project
topic: 插件底座统一生命周期协议（正交分配 ι⊥τ + 上传/更新自动切换与不可用自动关停 + 同族等价类迁移与幂等自愈 Π）
summary: 已完成并合入双端 dev（2b4ad86d0a67b11a5c54b82faa7b7ded4cc53557，未推送 origin），并在 taichuy-dev（7800 端口）部署实证通过启动对账自动修复滞留在 3.1.6 的「微信通知」通道至 3.1.7：封死 create_assignment 静默覆盖后门、收敛上传自动启动/覆盖切换/不可用自动关停与官方更新自动切换、补齐 schema 前置与缓存重上传预检、移除前端停用态绕过分支，并实现通知/模型/数据源同族等价类迁移与幂等投影自愈 Π。
created_at: "2026-12-08 16"
updated_at: "2026-12-08 16"
decision_policy: verify_before_decision
scope:
  - api/crates/control-plane-contracts/src/notification_migration.rs
  - api/crates/control-plane-contracts/src/ports/extension_ports/plugin.rs
  - api/crates/control-plane/src/plugin_management/family.rs
  - api/crates/control-plane/src/plugin_management/install.rs
  - api/crates/control-plane/src/plugin_management/install/source_installation.rs
  - api/crates/control-plane/src/plugin_management/managed_activation/mod.rs
  - api/crates/storage/durable/postgres/src/extension_repositories/plugin_repository/family_instances.rs
  - api/crates/storage/durable/postgres/src/extension_repositories/plugin_repository/version_retirement.rs
  - api/crates/storage/durable/postgres/src/extension_repositories/plugin_contribution_authority_repository.rs
  - api/crates/api/plugins-models/src/routes/plugins_and_models/plugins/extension_center
  - web/app/src/features/settings/components/extension-center/InstalledExtensionVersionSwitch.tsx
---

# 谁在做什么与动机

- **谁在做什么**：主控 Root Agent 完成根因取证与数学化平衡方案决策、落地前端版本切换收敛（`InstalledExtensionVersionSwitch.tsx`）与代码审计，调度远端 Codex（`gpt-6.2-astra`、`medium`、`danger-full-access`）在隔离 worktree 完成后端协议升级与测试，经三轮全新独立只读 QA（`qa-evaluation` Stage 1，关闭 B1–B4 与 R2-1）签收 `PASS` 后合入双端 `dev` 并部署验证 `taichuy-dev`。
- **为什么这样做**：此前 `wechat-chat-channels` 从 `3.1.6` 升级 `3.1.7` 时，因扩展中心更新未对 `1flowbase.extension-bus/v1` 执行切换、停用态切换被前后端拆分、且 `create_assignment` 在旧版 `disabled` 时允许 `ON CONFLICT DO UPDATE` 静默覆盖 `plugin_assignments` 却不迁移 `notification_instances`，导致渠道永久滞留旧版变成「通知类型不可用」。
- **核心数学不变量与边界**：
  - 耦合不变量：$\forall w, f, \forall r \in \mathcal{R}(w, f):\ \sigma(w, f) \neq \bot \implies \beta(r) = \sigma(w, f)$，零插件硬编码、零新依赖、零 DB 迁移。
  - 写算子正交（$\iota \perp \tau$）：`create_assignment` 同时校验入参与被替换的 `contract_version`，严禁静默覆盖受管分配（不论启停或实例数）及持有实例的旧版分配；旧版非受管插件的节点级 `enable_plugin` 仍保持多版本并存以支持多工作区并发预热。
  - 上传/更新收敛：上传首装自动启动、再次上传覆盖切换（新旧版本与缓存重上传均先过风控/兼容预检且先于族切换应用 managed schema）、目标不可用自动回退 `disabled` 并保全旧版本与绑定实例。
  - 同族等价类迁移与幂等自愈 $\Pi$：`commit_with_catalog`、`commit_provider_version_switch`（同 `contract_version` 过滤）与 `reconcile_family_instances`（启动对账与同版启用触发）覆盖通知、模型供应商与数据源三类绑定表，对兼容孤儿幂等重绑并记 `plugin.family_instances_reconciled` 审计日志，不兼容孤儿不静默改绑。
