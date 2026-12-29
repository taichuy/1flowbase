---
name: backend-development
description: 实现或审查 1flowbase api/ 的协议适配六域、统一调用内核、控制面业务、插件与 Host Service 契约、数学/状态机/PostgreSQL 原生建模及热冷存储边界。按渐进式路由按需加载对应 reference 与架构章节；需求决策用 problem-framing，正式验收用 qa-evaluation。
---

# Backend Development

## Outcome and Entry

把已确认目标落到唯一的后端语义 owner，守住**功能完整性 > 稳定性（可靠性） > 性能 > 可演进性**。进入 `api/` 先读 [api/AGENTS.md](../../../api/AGENTS.md)；改库代码前读 [crates/AGENTS.md](../../../api/crates/AGENTS.md) 与改动 crate 局部规则（改 HTTP 层必读 [crates/api/AGENTS.md](../../../api/crates/api/AGENTS.md)）。复用已确认的目标、授权与 AC，不重复审批；仅当业务语义、权限、历史数据影响或对外 contract 出现未决变化时回到 `problem-framing`，行为验证遵循 `test-driven-development`。

## Development Pipeline

1. **定契约面与语义 Owner**：区分外部业务调用、协议控制面与受管插件贡献，按 [interface-lifecycle](../../../docs/architecture/interface-lifecycle.md) 锁定调用身份、授权真值与状态写入口。
2. **选 Crate 落点与扩展形态**：HTTP 路由与 OpenAPI 落入 `crates/api/<domain>` 六域（`api-server` 仅作进程内装配根），业务决策与事务落 `control-plane`，稳定契约落 `*-contracts`；插件能力按治理边界区分可信 `HostExtension` 与受管 v2 `managed_service`。
3. **第一性原理与原生栈定界**：用 Rust 类型系统、确定性状态机、单次调用有界图/索引与 PostgreSQL 原生约束（见 [mathematical-and-storage-modeling](references/mathematical-and-storage-modeling.md)）收敛复杂度；严守热冷存储与容量边界。
4. **窄边界实现与反过度防御**：在协议/插件/存储入口一次性完成 `TryFrom` 校验，内部信任强类型不变量；不写多层重复判空、静默吞错或无授权兼容别名。
5. **分层静态门禁与定向行为验证**：先跑零链接成本的 Level 1 静态卫生检查，再用仓库包装入口按编译 target 做定向测试或 `api-debug` 运行态取证（见 [verification-and-hygiene-gates](references/verification-and-hygiene-gates.md)）。

## Core Invariants

**底座能力准入双条件律**：$x \in E_{\text{invariant}} \lor k(x) \ge 2 \lor x \in \partial\mathcal{P}$。仅接纳平台安全/一致性不变量（走通用生命周期钩子），或至少两个独立插件实用且净降复杂度的能力、仅底座可达的协议边界；其余留在插件。

**开源生态平权**：官方与第三方启用包的设置页同权，签名仅透明展示；`bundled_allowlist` 同验相对路径、拒绝符号链接、SHA-256 完整性与 Root 显式批准。

1. **三态独立与装配同源**：`api-server` 合并冻结 Registry 快照；实际 HTTP mount 与 Catalog 同源。调用终态（Kernel）、业务事务（`control-plane`/PG）与协议交付（Adapter）严格独立，断连不自动等于取消业务。
2. **原生栈优先与依赖禁令**：优先使用 Rust 标准库/既有 workspace 能力与 PostgreSQL 原生特性；**未经用户明确授权，禁止引入新的第三方依赖**。外部 HTTP 必须走 Host-owned Network Egress，禁业务模块裸建 `reqwest::Client`。
3. **热冷存储与零猜测容量上限**：`storage/ephemeral` 仅存短期高频（TTL 约 `5m`）、小型可重建启动/运行热数据；持久化上下文留存 PostgreSQL 按主键/索引按需读取。不对客户端载荷或表体积预设猜测性业务容量硬上限，也不在规则或代码中写死机器资源数值。
4. **底座收敛协议，插件保持单一**：stdio 多路复用、worker 生命周期（`per_call` / `actor_scope` 租约）、并发与流合并及 typed Host Service 统一归底座与 `runtime-extension-sdk`；受管插件不持平台数据库连接、不自建重复协议。
5. **后端唯一真值与零静默回退**：API 字段沿用领域/DTO 原名，前端需要筛选/排序/聚合时补职责单一的后端查询；AI Gateway 上游报错保留原始状态码与扩展字段，内部归档或 GC 故障不得覆盖上游错误。

## Read by Task

**渐进式加载原则**：架构文档定义系统关系，`AGENTS.md` 定义硬边界，本表按当前任务信号只加载命中的单篇 `reference` 或对应架构锚点，不预读无关专项。

| 任务信号 | 按需读取入口 |
| --- | --- |
| 新入口、认证 Principal、Binding/冻结计划、流式收尾或显式取消 | [interface-lifecycle](references/interface-lifecycle.md) → [请求与调用生命周期](../../../docs/architecture/interface-lifecycle.md#ingress-and-ownership) |
| HTTP 六域落点、新增写资源模板、中间件、审计或存储命名 | [implementation-rules](references/implementation-rules.md) → [crates/api/AGENTS.md](../../../api/crates/api/AGENTS.md) |
| API DTO 命名、字段兼容、`PageRequest` 分页、OpenAPI 合并或错误透传 | [api-design](references/api-design.md) |
| 状态机流转、多读模型同源锚点、事务边界或 `Resource Action Kernel` | [state-and-consistency](references/state-and-consistency.md) |
| 核心 vs 适配器、`HostExtension` vs 受管插件 v2、`PluginData` 或 Host Service | [boundary-design](references/boundary-design.md) → [插件组合](../../../docs/architecture/plugin-composition.md) / [插件数据模型](../../../docs/architecture/plugin-managed-data-model.md) |
| 状态爆炸、DAG/索引复杂度、流式跨块还原、PG 原生约束或 `ephemeral` 缓存判据 | [mathematical-and-storage-modeling](references/mathematical-and-storage-modeling.md) → [design-rules](../_shared/design-rules.md) |
| Rust 类型/锁/async 规范、安全作用域、反过度防御与完成前自检 | [rust-backend-practices](references/rust-backend-practices.md)（坏味道与判例查 [anti-patterns](references/anti-patterns.md) / [examples](references/examples.md)） |
| Level 1 五大静态门禁、`test-backend.js` target 选择、动态资源预算或 `api-debug` | [verification-and-hygiene-gates](references/verification-and-hygiene-gates.md) |
| 系统内置数据建模、`model_definitions`、metadata overlay 或 reconcile | [builtin-data-model-contract](references/builtin-data-model-contract.md) |
| 后台 `SettingsFeature` 注册、单接口 console operation 授权或 inventory | [console-settings-registration](references/console-settings-registration.md) |
| Agent Flow 节点 `input/debug/output` 三段真值或字段级 artifact 截断 | [agentflow-runtime-node-payload](references/agentflow-runtime-node-payload.md) |
| AI Gateway 协议转换、Responses 兼容、v3 历史证明或执行轨迹观察 | [Responses 兼容](../../../docs/architecture/ai-gateway/compatibility.md) / [执行证据](../../../docs/architecture/ai-gateway-observation.md) |
| 隐私脱敏双阶段核、流式 LIFO 还原或插件策略代际熔断 | [隐私脱敏架构](../../../docs/architecture/privacy-masking.md) |
| 事件中心、可靠 Outbox、Runtime 热回放冷恢复、有序树或选择性备份 | [插件与事件生命周期](../../../docs/architecture/plugin-lifecycle-contracts.md) / [事件中心](../../../docs/architecture/event-center/README.md) / [热回放](../../../docs/architecture/runtime-replay/README.md) / [PG 有序树](../../../docs/architecture/ordered-tree/README_CN.md) / [选择性备份](../../../docs/architecture/system-backup/README.md) |

## Evidence and Exit

直接风险与目标行为有真实执行证据即停；编译检查或静态扫描不代替行为测试，未运行的重型门禁标明原因与适用阶段，完成开发后交 `qa-evaluation` 验收。
