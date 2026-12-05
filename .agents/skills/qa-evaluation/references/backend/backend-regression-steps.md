# Backend Regression Steps

## Scope & Single Truth

评估范围命中后端协议路由、调用内核、`control-plane` 状态写入口、插件/Host Service、`storage` 或 DDL 迁移时按本顺序抽样。具体架构与实现规则以 [api/AGENTS.md](../../../../../api/AGENTS.md)、[api/crates/AGENTS.md](../../../../../api/crates/AGENTS.md)、[调用生命周期](../../../../../docs/architecture/interface-lifecycle.md) 及 `backend-development` 为唯一真值；QA 按阶段漏斗裁剪执行（见 [gate-lanes.md](../governance/gate-lanes.md)），纯文档改动不跑 Cargo。

## 6-Step Sampling Sequence

1. **对齐契约与范围**：明确本次目标、AC、受影响的协议域（`public-gateway`、`applications`、`console-settings`、`mcp`、`plugins-models`、`console-interaction`）或底层 crate owner。
2. **跑最小非重叠后端门禁（先静后动，禁同包拆多次进程）**：
   - 若尚未覆盖静态检查且无需跑 `test-backend.js`，先跑秒级 $L_0$：`check-rust-backend`、`pagination-hygiene`、`schema-hygiene`、`console-operation-registry-hygiene` 中命中的单项。
   - 复用仍有效的开发测试收据（核实绑定 SHA 且通过用例数 $>0$）；仅对缺失风险用 `node scripts/node/test-backend.js --workspace --test <target>` 或 `--package <crate> --lib --filter <module>` 聚批补测（注意：`test-backend.js` 已内含 `check-rust-backend`，切勿重复前置单跑；且单跑 `--package api-server` **不覆盖**六个协议适配域库内单测）。
   - 全量 `verify-backend.js` / workspace `clippy` 属 Stage 2/3 或 CI 范围，不在 Stage 1 本地默认拉起。
3. **抽样协议适配层与运行态边界**：
   - 核查新路由与 OpenAPI 片段位于所属 `crates/api/<domain>`（无域间 Cargo 边，`api-server` 仅做装配与合并），请求经冻结 Binding/Plan 进入 Kernel。
   - 核查 DTO 字段沿用领域原名、无敏感字段直接序列化；**AI Gateway / Runtime 上游报错必须保留原始状态码、错误体与扩展字段（严禁把宿主透传上游排障信息误判为泄漏，真正缺陷是内部归档/GC 覆盖或吞掉上游报错）**。
   - 仅当需验证真实服务鉴权链、CSRF 或环境配置差异时，使用 `node scripts/node/api-debug/cli.js [METHOD] <path> --expect-status <code>` 取证（产物落 `tmp/test-governance/api-debug`，禁手写临时登录脚本）。
4. **抽样状态写入口与插件治理边界**：
   - 关键状态修改统一经 `control-plane` 命名 command 或 `Resource Action Kernel` action，编排权限、事务、幂等与审计；调用终态、事务提交与协议交付三者独立，断连不自动等于业务取消。
   - 核查可信 `HostExtension`（进程内、重启生效、`ext_<id>__*` sidecar 表）与受管插件 v2（`managed_service` 免重启代际发布、`PluginData v1`、`actor_scope` 租约、`runtime_host_call/v1` 零信任回调）未越界；业务模块未私自 `reqwest::Client::new()`，受管插件未持平台 DB/Redis/MQ 连接。
5. **抽样存储热冷、分页与迁移分层**：
   - `control-plane-contracts` 独占 adapter-facing port，`storage-durable-postgres` 只做 SQL/事务/mapper，不混业务规则与状态流转。
   - `storage/ephemeral` 仅存约 `5m` 小型可重建热数据，未塞入持久会话全量历史，也未臆造拍脑袋容量硬上限。
   - 分页走 `domain::PageRequest` checked offset 且空 `OFFSET` 页独立回查 `COUNT(*)`；删用户历史保留查询未使用强制用户存在的 `INNER JOIN`；`scope_id` / `SYSTEM_SCOPE_ID` / `application_id` 命名贯穿一致。
6. **结算 Blast Radius 与未验证项**：确认共享契约消费者、`dependency_boundaries`（若有 Cargo 边变动）及跨平面影响已闭合；缺少运行证据的项降级标为 `未验证，不下确定结论`。
