# Backend Pressure Scenarios

## Scenario 1: Over-Defensive Fallback Masking Real Faults

- **症状**：为“防止报错”，在 service 与 repository 连续对可选查询结果写 `.unwrap_or_default()`，在分页缺失时写 `total_count.unwrap_or(rows.len() as i64)`，或在 AI Gateway 内部日志归档失败时覆盖掉上游供应商原本返回的 `429/400` 详细错误体。
- **判定与收敛**：立即停止。内部容错不能篡改业务事实或吞掉真实故障：数据库错误用 `Result` 显式上抛；空 `OFFSET` 页独立执行 `COUNT(*)`；上游协议报错原样透传状态码与扩展字段，内部观测/GC 失败独立记录日志而不覆盖主响应。

## Scenario 2: Caching Durable Context vs Call-Scoped Index

- **症状**：编排图校验或目录装配每次扫描较慢，开发者打算把展开后的完整历史 JSON 树或可变邻接表长期挂进全局 `Mutex<HashMap>` 或 `storage-ephemeral`。
- **判定与收敛**：区分生命周期——单次请求内的重复查找在调用栈内构建只读借用索引/游标 BFS（请求结束即释放，零跨请求状态）；跨请求高频读取且启动必需的小型可重建快照（如已发布编排启动拓扑）才入 `storage-ephemeral`（TTL 约 `5m` 并绑定代际失效）；大体量对话与运行历史留存 PostgreSQL 按主键/索引或紧凑哈希证明按需读取。

## Scenario 3: Choosing Plugin Kind For System-Scoped Subprocess Feature

- **症状**：新插件需要通过子进程执行外部命令（如 SSH 巡检或日志同步），同时需要 `/settings/<plugin>` 配置页、持久表、出站凭据和 MCP 工具，开发者因其为 `system` 作用域准备实现为 `HostExtension` 或在 `api-server` 硬编码专属路由。
- **判定与收敛**：选型错误。子进程执行 + 系统配置 + 数据表 + 设置页完全属于受管插件 v2 范畴：使用 `managed_service`（`scope: system`，免重启代际发布）+ `settings_pages` + `Plugin Managed Data Model`（`owned_collections`）+ `runtime-extension-sdk`（按需选用 `actor_scope` 租约、`execution.gate`、`http-egress/v1` 或 `application-logs/v1`），不升级为 `HostExtension`。

## Scenario 4: Disconnect Treated As Business Cancellation

- **症状**：客户端SSE/HTTP 连接中途断开时，流式桥接任务被直接 drop，或者开发者在 socket close 分支顺手调用了业务 `cancel()`，导致后台本应继续完成的运行被误杀或 `InterfaceStreamCompletion` 收尾丢失。
- **判定与收敛**：严格拆开协议连接、调用收尾与业务取消三个维度——外层宿主任务必须持有并等待 `InterfaceStreamCompletion::complete()` 完成有界收尾；socket 断开只停止协议写入，只有收到显式取消指令才走 `RuntimeExecutionPort::cancel(request_id)` 并等待实际 carrier 回收。
