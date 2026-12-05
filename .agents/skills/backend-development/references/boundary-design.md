# Stable Core Vs Adapter Boundary

| 判断问题 | 放核心（Domain / Control Plane） | 放适配层（API Domain / Storage / Runtime Adapter） |
| --- | --- | --- |
| 是否允许执行该业务动作与权限裁决 | Yes | No |
| 状态集合与流转是否合法 | Yes | No |
| HTTP / SSE / WS / MCP / 第三方供应商字段映射 | No | Yes |
| SQL、连接池、stdio 帧编解码、进程监管细节 | No | Yes |
| 外部响应投影与协议错误码封装 | No | Yes |
| 事务意图、幂等边界与审计事实产生 | Yes | No |

## Interface Plane

协议适配与业务核心之间由 `interface-runtime` 承载协议无关的 Canonical Interface Plane：每次调用固定一个编译期冻结的 Registry snapshot 与 Invocation Plan，按固定阶段执行密封 Principal、Core 授权/准入、有序扩展 veto、Before/After/Failure Hook 与有界 Completion（见 [interface-lifecycle.md](interface-lifecycle.md)）。它不拥有凭证原文解析、业务事务、Outbox 投递或子进程宿主。

## Working Rules

- 核心层回答“该不该做、状态如何合法演进”；适配层回答“怎么接入协议、怎么转换 wire 结构、怎么持久化落地”。
- 能力边界按职责命名（`storage-durable`、`storage-ephemeral`、`storage-object`、`RuntimeExecutionPort` 等六个窄 RuntimeBackend Port），不把具体实现名（如 PostgreSQL、Redis）耦合进核心语义。
- `orchestration-runtime` 只持有 `RuntimeExecutionPort`；完整 `RuntimeBackend` 只停留在 `api-server` 装配根与能力装配层，从唯一 Slot Backend 内部投影窄 Port。
- 一改外部协议字段名就要改 `domain` 或 `control-plane` 核心规则，说明边界已经泄漏。

## Managed Plugin v2 & Shared SDK Boundary

遵循**底座收敛通用复杂度、插件保持职责单一**原则（详见 [插件组合](../../../../docs/architecture/plugin-composition.md) 与 [Plugin Managed Data Model](../../../../docs/architecture/plugin-managed-data-model.md)）：

- **底座与 `runtime-extension-sdk` 统一承接**：`stdio_json_multiplex_v1` 协议编解码、worker 进程监管（默认 `per_call`；有状态会话可声明 `actor_scope` 按可信 actor 复用进程并配合 `runtime_worker_retention/v1` RAII 资源租约）、执行并发与采样共享（`serialized` / `parallel`、`invalidates_workers`、`shared_source` 合并生产者、`shared_snapshot` 短期缓存、`execution.gate` 排队许可），以及 `runtime_host_call/v1` 多路复用 Host Service。
- **受管插件声明式开放契约**：通过 `managed_service`（支持 `scope: system` 或 workspace，安装/升级/切版构建候选代际免重启发布）、可选 `settings_pages`、`/plugins/{plugin_code}` MCP 工具投影及声明式 `data_models`（`owned_collections` 与跨插件 `resource_exports` / `resource_imports`）接入底座；纯前端贡献不引入子进程。
- **Typed Host Service 零信任注入**：`PluginData v1`、`file-read/v1`、`file.import.resource`、`application-logs/v1`、`http-egress/v1`（经宿主 Network Egress）、`privacy-masking/v1` 与 `authentication_providers` 均由 Host 注入真实 `publisher/plugin/workspace/actor/deadline` 并逐次重验当前有效贡献授权；worker 请求不得自报可信身份，也不得获取 SQL、平台数据库连接、宿主登录凭据或本机物理 `PathBuf`。

## Host Extension & Infrastructure Boundary

- `Boot Core` 拥有启动策略、扩展库存、权限目录、主存储连接与 `Resource Action Kernel`。
- `HostExtension` 仅用于需要原生进程内 factory、认证适配器或宿主基础设施实现的 `system/root` 级可信模块（boot-time 激活、重启生效）：通过 manifest contribution、kernel hook/validator、`ext_<id>__*` sidecar 迁移扩展宿主，不直接改 Core 真值表，不裸开未登记 HTTP 路由。
- `storage-ephemeral`、`cache-store`、`distributed-lock`、`event-bus`、`task-queue`、`rate-limit-store` 是宿主基础设施 contract；Redis、NATS、RabbitMQ 等外部中间件只能作为 `HostExtension` provider 注册，不在 Core 用环境变量 `if-else` 硬切具体后端，也不向受管子进程直接暴露基础设施连接。
- `task-queue` 按 at-least-once、idempotency key 与 visibility timeout 设计；需要跨事务可靠投递的领域事件先随业务事务原子写入 durable Outbox。
