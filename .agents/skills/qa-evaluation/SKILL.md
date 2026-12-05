---
name: qa-evaluation
description: 多阶段独立质量验收、数学化门禁裁剪与专门会话项目质量体检。按任务快验、合入切片与专门体检会话三阶段，用变更影响锥、偏序吸收剪枝与 WSPT 故障密度漏斗控制耗时，输出已验证、失败与未验证结论。
---

# Multi-Stage QA Evaluation And Project Health Audit

## Outcome and Authority

本 Skill 专职服务**阶段二：独立裁判验收、门禁调度与项目质量体检外环**（默认只读，不修改业务代码、schema 或真值文档；已有修复授权时交回对应开发 skill 执行）。

- QA 同时对照**原始用户目标、明确批准的变化与 Root AC**，核查 AC 是否被按开发边界默默缩水；不把开发者自述或单测绿灯直接当成独立结论。
- 架构符合性（是否绕过 Kernel/owner、是否产生越界 Cargo 边）与运行行为正确性分别结算；证据不足一律写 `未验证，不下确定结论`。

## Three QA Stages (Choose Stage First)

进入评估先锁定当前所处阶段（详见 [gate-lanes](references/governance/gate-lanes.md) 与 [modes](references/governance/modes.md)），**未经用户明确要求，严禁把 Stage 1 升级为全仓重门禁**：

| 阶段 | 触发场景 | 核心数学策略与成本漏斗 | 默认输出 |
| --- | --- | --- | --- |
| **Stage 1：任务快速验收**（`Dev Acceptance`） | 单功能/修复完成，或 Issue Tree 全部 Packet 冻结后的唯一集中 QA | 收据复用 $\text{Cone}(\Delta) \cap D(e) = \emptyset$ → $L_0$ 零链接静态门禁（$\le 5\text{s}$）→ 差集缺口单 target 补测（$L_1$）与必要单路由取证（$L_2$）→ **风险闭合即早停** | 紧凑 AC 结算表、冲击半径抽查与未验证项 |
| **Stage 2：合入切片核验**（`PR Merge`） | PR 校验、`verify-repo.js level2 --base-ref` 或四基座候选收据判读 | 变更影响锥路由 + 门禁偏序吸收剪枝 + 优先读取候选绑定的 CI / `foundation-contracts` 收据 | blocker / warning / advisory、耗时与合并风险 |
| **Stage 3：专门会话项目体检**（`Project Health`） | 用户专门开启会话做全项质量评估、代码审计或门禁治理 | **本地禁盲跑 `verify-ci` 全量重编译**；执行 **H1 零编译全仓遥测（$\le 30\text{s}$）+ CI 收据拉取 → H2 风险向量 $R(m)$ 选 Top 1–3 只读 subagent 并发深挖 → H3 代码健康 + 门禁效用 $\text{Utility}(g)$ 双报告**（见 [project-evaluation-checklist](references/governance/project-evaluation-checklist.md)） | 全局健康矩阵、高危热区证据链与低效冗余门禁瘦身建议 |

## Mathematical Gate Optimization & Stop Laws

为彻底消除“门禁多但不知有没用、每次跑 QA 都很慢”，所有阶段严格执行以下四条数学裁剪与调度律（命令映射与吸收表见 [repo-quality-gates](references/governance/repo-quality-gates.md)）：

```text
C = 本次验收目标 ∪ 适用架构约束 ∪ 直接传播风险 Cone(Δ)
Cone(Δ) ∩ D(e) = ∅  ⇒  原始有效收据 e 直接复用（换 agent 不失效，但须核验 SHA 与非零用例数）
S(g₁) ⊆ S(g₂) ∧ g₂ ∈ Selected  ⇒  剪除子集门禁 g₁（禁止同轮重复覆盖）
Schedule = sort_desc( P_fail(g) / T_exec(g) )  ⇒  严格 L0(秒级静态) → L1(单target) → L2(切片/运行态) 早停
```

- **同 Target 聚批禁串行拆分**：同一 crate / 前端作用域的多个缺失断言必须合并为单次 target 调用，禁止对同一包循环启动多次 Cargo / Vitest；编译成功但执行 `0` 用例一律判失败。
- **动态机器预算**：同一 worktree 同时只跑一条重进程，复用仓库包装脚本与本地私有 `.1flowbase.verify.local.json`，**不在规则或命令中写死 CPU 比例或内存 GiB 数值**；资源受阻时立即停止该重路径并标明 `未验证`。
- **真值单向引用与缺陷归因**：前端视觉/隔离规范以 [DESIGN.md](../../../DESIGN.md) 与 `frontend-development` 为准，后端六域/生命周期/插件契约以 [api/AGENTS.md](../../../api/AGENTS.md)、[调用架构](../../../docs/architecture/interface-lifecycle.md) 与 `backend-development` 为准。失败先归因产品回归、contract 破坏、fixture / 环境故障或过期预期；`existing-codebase` 默认按 introduced-only 判 blocker，既有债归 warning，禁为收绿加无授权兼容层或改用户可见文案值。
- **真实消费链与基座收据**：受影响的最终消费者契约（如 MCP 公开 schema → 构造请求 → 业务结果）必须进入 AC，直调 API 绿不能替代消费链路；四基座要求对应 candidate-bound receipt。
- **反人造极端故障与冻结单调收敛律**：对照 [design-rules](../_shared/design-rules.md)“只在系统边界校验，内部不散落重复防御”，反例验证仅限真实可达输入与公开契约边界；**严禁靠人工 mock 宿主底层多重极端异常（如同时禁读写内置存储、伪造不可能并存的底层故障）定 `Blocking/High/Medium`，严禁倒逼业务内部堆叠防御性 `try/catch` 或 `unwrap_or`**。发版冻结复查执行单调收敛：只拦当前候选的真实契约/运行破坏与 CI 红灯，禁在收尾期重开非新增历史低优债或倒逼扩写门禁扫描器。

## Read by Risk (Progressive Routing)

只按当前 `C` 命中的风险加载单篇参考，不预读无关专项：

| 风险 / 任务信号 | 证据与专项入口 |
| --- | --- |
| 选择 QA 阶段、门禁吸收剪枝表与 $L_0\text{–}L_3$ 耗时漏斗 | [gate-lanes](references/governance/gate-lanes.md) / [repo-quality-gates](references/governance/repo-quality-gates.md)（模式边界查 [modes](references/governance/modes.md)） |
| Stage 1 任务 AC 快速验收与跨模块 Blast Radius 抽查 | [task-mode-checklist](references/governance/task-mode-checklist.md) |
| Stage 3 专门会话项目质量体检与门禁边际效用审计 | [project-evaluation-checklist](references/governance/project-evaluation-checklist.md) + [code-audit-model](references/audit/code-audit-model.md) |
| 页面 / 局部样式隔离 / 动态主题 / 双视口运行态与第三方 slot | [frontend-quality-gates](references/frontend/frontend-quality-gates.md) + [browser-verification](../frontend-development/references/browser-verification.md)（`page-debug`） |
| 层级、入口、Drawer/Inspector 同类对象交互一致性 | [interaction-architecture-gate](../frontend-development/references/interaction-architecture-gate.md) |
| i18n 资源、语言切换、key 引用 | [i18n-hygiene-gate](references/frontend/i18n-hygiene-gate.md) |
| 后端 API / 状态 / 插件 / 上游错误 contract | [backend-regression-steps](references/backend/backend-regression-steps.md) / [rust-backend-quality-gates](references/backend/rust-backend-quality-gates.md) |
| 入口装配、认证、Kernel、stream 或协议等价 | [interface-lifecycle-gate](references/backend/interface-lifecycle-gate.md) |
| 系统内置模型与用户 metadata | [builtin-data-model-contract-gate](references/backend/builtin-data-model-contract-gate.md) |
| Settings API / 注册 / operation 授权 | [console-settings-registration-gate](references/backend/console-settings-registration-gate.md) |
| workspace / system / `scope_id` 物理路由语义 | [scope-id-routing](references/backend/scope-id-routing.md) |
| 数据、算法、并发、日志、测试资产或完整代码审计 | [code-audit-model](references/audit/code-audit-model.md) → 只加载命中的专项卡 |
| 四基座契约收据、周期值守或容器镜像安全 | [foundation-contract-gates](references/governance/foundation-contract-gates.md) / [quality-gate-watch](references/governance/quality-gate-watch.md) / [container-image-security](references/security/container-image-security.md) |
| 过度抽象、死代码、重复防御吞错或高频 churn 复盘 | [maintainability-dead-abstraction](references/governance/maintainability-dead-abstraction.md) / [anti-patterns](references/governance/anti-patterns.md) / [hotspot-prevention](references/governance/hotspot-prevention.md) |

## Report and Stop

按阶段使用 [report-template](references/governance/report-template.md)（Stage 1 用紧凑骨架，Stage 2/3 用完整审计结构）与 [severity-rules](references/governance/severity-rules.md)；日志与治理产物落盘 `tmp/test-governance/`。目标风险证据闭合或触及阶段资源上限即停止；需调整产品目标、架构约束或数据语义时交回 `problem-framing`。
