# Implementation Rules

## When / Then Rules

- When 新增或修改 HTTP / SSE / WebSocket / MCP / WebMCP 入口，then 放入 `api/crates/api/<domain>/src/routes/` 所属协议适配域（`public-gateway`、`applications`、`console-settings`、`mcp`、`plugins-models`、`console-interaction`），通过冻结 Binding/Plan 进入 Kernel，typed Handler 后的状态变化进入 `control-plane` service command 或 `Resource Action Kernel` action；`apps/api-server` 仅保留唯一进程内装配根与 `health`，域间禁止建立 Cargo 依赖边（见 [interface-lifecycle.md](interface-lifecycle.md)）。
- When 维护 OpenAPI 文档片段，then 在所属域 `src/openapi/` 生成并在 `api-server` 按 `application → console → extensions` 顺序合并，保持既有碰撞优先级。
- When 修改请求链路约束，then 放入 `crates/api/kernel/src/host/middleware`（根 middleware 仅作 facade）；middleware 不写业务状态。
- When 新增关键写动作，then 同步设计 service/action 入口、权限、审计、幂等和回归测试；修改成员、角色、权限、数据建模定义或会话安全边界时必须写审计日志。
- When 写动作影响 session 安全边界，then 经过显式 service；需要 CSRF 保护的会话写接口必须校验 `x-csrf-token`。
- When 发起外部 HTTP 请求，then 必须从 Host-owned Network Egress 边界取得 client 并声明闭合消费者语义；业务模块禁止直接构造 `reqwest::Client`。
- When 新 Core 写动作要成为 `HostExtension` 扩展点，then 先进入 `Resource Action Kernel`；未进入 kernel 的裸路由不是 hook 扩展点。
- When `HostExtension` 实现或增强可信宿主契约，then manifest 声明 contribution，native entrypoint 只注册已声明的 resource、action、hook、route、worker、migration（使用 `ext_<normalized_extension_id>__*` 命名空间，不改 Core 真值表）和 infrastructure provider；启停或升级写 desired state，重启生效；pre-state infra provider bootstrap 在 `ApiState`、session store、control-plane 与 router 构造前运行。
- When 受管插件贡献业务服务、设置页面、MCP 工具或数据表，then 走 v2 `managed_service`、`settings_pages`、`Plugin Managed Data Model` 与 `runtime_host_call/v1` typed Host Service 契约（免宿主重启按代际发布，详见 [插件组合](../../../../docs/architecture/plugin-composition.md)）；不因需要 `system` 作用域、子进程执行、设置页或物理表而升级为 `HostExtension`，也不自行挂载裸路由或直连平台数据库。
- When data-source plugin 接入外部数据库、SaaS 或 API，then 声明 `consumption_kind: runtime_extension` 与 `slot_codes: [data_source]`；连接密文、OAuth callback、预览生命周期与主库导入落盘由宿主和 `data-source-platform` 拥有。
- When runtime 数据建模定义或字段缺少物理表 / 列，then 标记不可用；不健康元数据不进入 runtime registry。
- When 命名存储边界，then 保持 `storage-durable`、`storage-ephemeral`、`storage-object`；不改名为 cache，不新增冗余 `Driver` 包装层，仅在存在真实存储结构转换时新增 mapper。
- When 删除用户或查询历史归属资源，then 保留业务资源、会话与账务历史（无用户级联删除外键），查询使用允许用户缺失的关联（姓名/账号可空），不用依赖用户仍存在的 `INNER JOIN`。
- When 新增测试，then 纯模块单测随所属 crate 放入 `src/_tests`；跨层 `control-plane + PostgreSQL` 行为验收放 `crates/control-plane-postgres-tests`；完整 HTTP 与跨域宿主装配测试放 `apps/api-server/tests/`。

## Minimum Footprint for New Write Resources

When 新增完整业务写资源，按职责落到以下 canonical 位置（不拆空壳转发层）：

- `crates/api/<domain>/src/routes/<resource>.rs`（协议 DTO、参数解析、Binding 绑定与响应投影；必要时同步域 `src/openapi/`）
- `crates/domain/src/<resource>.rs`（纯领域对象、newtype 与状态不变量）
- `crates/control-plane/src/<resource>.rs` 或 `mod.rs`（Use Case、权限裁决、状态流转、事务与审计）
- `crates/control-plane-contracts/src/ports/<resource>.rs`（adapter-facing repository trait 与持久化投影；业务侧专用端口留在 `control-plane`）
- `crates/storage/durable/postgres/src/<resource>_repository.rs` 或 `crates/storage/ephemeral/src/<resource>_repository.rs`（实现持久化契约；DDL 迁移统一放 `crates/storage/durable/postgres/migrations` 并遵守 `schema-hygiene`）
- 对应 crate 的 `src/_tests` 及必要的跨层集成测试
