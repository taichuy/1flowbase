---
memory_type: project
topic: 插件数学化容错底座（Γ∘Ξ∘Γ 闭式求解 + 租约划分守恒 + 逃生通道 + 前端隔离态诊断）
summary: 已完成并合入双端 dev（15bf837e49e1b8f6e68b66f352df19690d585e10，装配候选 f685b9ea297a8f65c2fb19600e69f361265afce8，未推送 origin）：以 Γ∘Ξ∘Γ 闭式作用域求解器、PostgreSQL 租约划分守恒 S* ⊔ Q* = E_db、节点级隔离保留全局 desired_state、启停逃生通道解死锁及前端强契约隔离诊断，根治旧不兼容插件拖垮整站与连坐健康插件的缺陷，并移除未上线的 20261208010000 临时迁移。
created_at: "2026-12-08 12"
updated_at: "2026-12-08 12"
decision_policy: verify_before_decision
scope:
  - api/crates/domain/src/model_provider.rs
  - api/crates/control-plane/src/scope_solver
  - api/crates/control-plane/src/plugin_management
  - api/crates/storage/durable/postgres/src/extension_repositories/plugin_contribution_authority_repository
  - api/apps/api-server/src/extension_bus/managed_activation
  - api/apps/api-server/src/internal/startup_assembly.rs
  - web/packages/api-client/src/console
  - web/app/src/features/settings
---

# 谁在做什么与动机

- **谁在做什么**：主控 Root Agent 制定平衡数学方案并主导本地前端交付（WP-F1/FIX-F1/FIX-F2）与代码审计，调度远端 Codex（`gpt-6.2-astra`, `medium`, `danger-full-access`）完成后端实现与补测（WP-B1..B3/FIX-B1），并经三轮独立只读 QA（`qa-evaluation` Stage 1）验证后合入双端 `dev`。
- **为什么这样做**：旧实现在 `reconcile_all_installations`、`managed_services::load`、`prepare_packages` 与 `lock_contribution_authority_batch` 四处把 `desired_state = active_requested` 硬耦合为全量准入集，导致单个不兼容旧插件（如声明退役 `authentication.verify` 的 `github-login@0.1.1`）毒化其余 7 个健康系统插件、击穿 `api-server` 启动并锁死 `disable_plugin`/`switch_candidate`。
- **决策背后动机**：采用分层作用域偏序 $H_n \prec \texttt{SYSTEM\_SCOPE} \prec \{w_i\}$、四分故障等价类（`host` fail-closed / `node` / `contract` / `graph`）、线性闭式算子 $S_{\text{static}}^* = \Gamma(\Xi(\Gamma(S_0)))$（Kahn 良基最小不动点自动剔除缺失依赖与依赖环 + 独占键纤维对称排斥顺序无关）及租约划分守恒 $S^* \sqcup Q^* = E_{\text{db}}$；全部隔离保持在节点运行态而不改写全局 `desired_state`（兼容多节点滚动升级与回滚），零新增第三方依赖、零新增 SQL 迁移；无固定截止日期。

## Control Ledger & Verified Baseline

- **双端 `dev` 一致合并 SHA**：`15bf837e49e1b8f6e68b66f352df19690d585e10`（装配候选 `f685b9ea297a8f65c2fb19600e69f361265afce8` 合并至推进后的基线 `a88def6c4`；已清理远端未上线的 `20261208010000` 迁移文件及开发库 `_sqlx_migrations` 对应记录；未推送 `origin/dev`，未触碰 `7600` 端口及远端无关 `storage_maintenance` 改动）。
- **已结算 AC**：AC-1（无迁移隔离旧 `authentication.verify` 并保持健康节点处理真实事件）至 AC-7（80/80 DTO 契约、双语 `zh_Hans`/`en_US` 零 `plugin_fault:` 泄露、`i18n-hygiene`/ESLint/`tsc`/`vite build`/85+12 前端用例、桌面 `1440×900` 与移动 `390×844` Chromium 渲染）全部结算通过；远端 `taichuy-dev` 在 `dev-up` 重建后即可直接在运行态验证。
