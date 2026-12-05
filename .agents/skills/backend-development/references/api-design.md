# API And Contract Design

## Core Contract Rules

| 维度 | 契约要求 | 落地方式 |
| --- | --- | --- |
| 语义原名一致 | 前后端与领域零歧义，后端是唯一真值 | DTO 字段名与领域模型/持久化语义保持一致；禁止为迎合前端展示文案另起接口别名字段 |
| 单接口单动作 | 降低人类与 AI/MCP 调用构造错误率 | 单个接口只表达一个明确业务动作，请求体浅平；禁止把预查询、校验、保存、发布揉成超大复合端点 |
| 后端承接聚合与筛选 | 避免前端拼装兼容或全量拉取 | 前端缺少业务字段、排序、过滤或汇总结果时，提供职责单一的后端查询/DTO |
| 错误分层与上游保真 | 客户端能准确区分调用错误、权限拒绝与上游故障 | 内部错误经 `api-host-kernel` 映射为稳定 HTTP 错误码（不裸露 `sqlx` / `anyhow`）；AI Gateway 跨协议链路（`映射协议 → AI Native → 供应商`）保留上游原始状态码、错误对象与扩展字段，内部归档/GC 异常不得覆盖上游报错 |

## Field Compatibility Discipline

- 默认只输出当前 canonical 字段，不双写同义字段。
- 确有外部已发布契约必须短期兼容旧字段时，必须在兼容代码最近行显式标记 `@field-contract-compat source=... alias=... remove_by=yyyy-mm-dd`，配套废弃计划与测试，并让 `repo-hygiene` 以 warning 持续追踪，到期清理。

## Collection, Pagination And Filter Contracts

- **分页算术安全**：统一使用 `domain::PageRequest` 的有界签名分页与 checked offset helper 计算偏移量；禁止在各 repository 手写 `(page - 1) * page_size`（由 `pagination-hygiene` 拦截溢出风险）。
- **总数真实性**：禁止用当前页长度伪造缺失总数（如 `total_count.unwrap_or(items.len())`）；PostgreSQL 若使用窗口函数 `COUNT(*) OVER()` 搭配 `OFFSET`，当越界空页返回 `0` 行时必须独立执行 `COUNT(*)` 回查真实总数（避免前端误判总记录数为 `0`）。
- **集合路径与特殊 ID 消歧**：管理集合分页遵循 `/page` 端点约定（如 `/api/console/mcp/{instances,tools,interface-capabilities}/page`）；当资源业务 ID 可能与字面量 `page` 冲突时，单项读取支持 `by-id?<resource>_id=...` 无损消歧；多 ID 无损传输优先支持明确的数组参数（如互斥的 `*_ids_json`），空数组语义为不匹配任何项。
- **筛选表达式单次编译**：字符串筛选入口编译一次 `ResourceFilterExpr` 后同时供校验与查询消费；批量写/删动作必须要求显式主键列表或非空已验证过滤条件，拒绝空条件全表误操作。

## OpenAPI, Console Operation & Protocol Projection

- **Console Operation 单点映射**：每个 `/api/console/*` 可配置接口保持 `1 operation ↔ 1 method + route template`（仅 `Authenticated` 允许聚合），由所属 API owner 提供独立静态英文 `summary + description` 编译进全量 interface catalog；operation 本身只承载授权语义，不夹带 UI `label_ref`。
- **OpenAPI 域级生成与确定性合并**：各协议域在 `crates/api/<domain>/src/openapi/` 生成片段，`api-server` 按 `application → console → extensions` 固定顺序合并；共享只读投影（如文档或日志摘要投影）可复用具名内部投影函数，但各入口保留独立 `Interface Contract ID`，不直接把完整内部业务 DTO 裸序列化出去。
- **多协议同核**：GUI/HTTP 与 MCP/WebMCP 访问等价业务能力时进入同一 Canonical Interface Kernel 与 `control-plane` 权限/状态规则，只在适配层做协议投影与返回控制（如 MCP 内联预算与按需续读）。
