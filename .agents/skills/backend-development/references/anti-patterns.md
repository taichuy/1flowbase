# Backend Anti-Patterns

| 反模式 | 风险与二阶后果 | 正确做法 |
| --- | --- | --- |
| 新路由继续塞进 `apps/api-server/src/routes` | 破坏 HTTP 六域编译隔离，漏掉域级测试发现与 OpenAPI 归属 | 放入所属 `crates/api/<domain>/src/routes`，`api-server` 只做装配与合并 |
| 协议/供应商细节泄漏进 `control-plane` 或 `domain` | 外部协议一改就牵动核心业务规则与事务 | 在 `crates/api` 或 Runtime/Provider 适配层完成转换，核心只收稳定领域命令 |
| 多入口/Repository 顺手改业务状态 | 状态流转不可追溯，审计、Outbox 与 hook 被绕过 | 状态变更收敛到唯一 `control-plane` command 或 `Resource Action Kernel` action |
| 过度防御性编程（层层重复校验、`unwrap_or_default` 吞错、给旧测试留兼容死分支） | 掩盖真实数据库/上游故障，制造幽灵状态与维护噪音 | 入口 `TryFrom` 一次校验后内部信类型；失败显式 fail closed，过期测试直接更新 |
| `total_count.unwrap_or(items.len())` 或 `COUNT(*) OVER()` 漏空页重算 | 越界页把真实总数抹成 `0` 或单页长度，破坏前端分页器 | 用 `domain::PageRequest` checked offset，空 `OFFSET` 页独立回查 `COUNT(*)` |
| 把大体量持久历史塞进 `storage-ephemeral` 或跨请求保存临时遍历索引 | 内存膨胀、多代际状态串味、违背数据库唯一真值 | `ephemeral` 仅存约 `5m` 小型可重建热数据；调用内索引随请求结束释放，历史按 PG 索引查 |
| 臆造客户端载荷/表大小硬上限（如写死 `2 MiB` / `1000` 条拒绝） | 截断合法大上下文/长工作流，破坏功能完整性 | 用流式解析、哈希链证明（如 `v3` digest）、分页/游标与背压窗口调度传输 |
| 业务模块直接 `reqwest::Client::new()` 或受管插件索要 SQL/DB 连接 | 绕过宿主出站安全策略与插件多租户/代际权限隔离 | 外部 HTTP 走 Host Network Egress；受管插件走 `PluginData v1` 与 typed Host Service |
| 把需要 `system` 作用域、设置页或子进程的业务插件做成 `HostExtension` | 被迫引入原生进程内编译与重启生效，丧失热切换与沙箱隔离 | 除认证 factory、进程内宿主契约与基础设施 provider 外，统一用受管 v2 `managed_service` |
