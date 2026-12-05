# Task Mode Checklist (Stage 1 Fast Acceptance)

## Fast Entry Gate

1. **锁定原始目标**：核对用户原始需求与已批准变更，确认实现与 AC 没有把跨层消费链路或边界条件悄悄缩水。
2. **先验开发收据，再补差集**：按 $\text{Cone}(\Delta) \cap D(e) = \emptyset$ 核实开发者提供的单测收据（绑定当前 diff、通过用例数 $>0$、断言锁住真实不变量而非照抄实现）；只对缺失风险按 $L_0 \to L_1 \to L_2$ 补最小门禁。
3. **诚实结算**：无法在当前环境或成本上限内取证的项，直接标 `未验证，不下确定结论`。

## Core Acceptance Checks

| 检查面 | 独立核验问题（对照唯一真值源） | 最小充分证据 |
| --- | --- | --- |
| 功能与 AC 闭合 | 目标主路径、异常分支与极值边界是否真正打通 | 定向单测/集成收据、运行响应或截图 |
| 前后端字段与唯一真值 | 字段是否沿用后端 DTO / 领域原名，前端是否零输出兼容拼装；确需兼容是否带 `@field-contract-compat`、计划与测试 | DTO / API 消费代码、`repo-hygiene` 报告 |
| 前端视觉与局部隔离 | 若涉及 UI：是否遵守 [DESIGN.md](../../../../../DESIGN.md) 温润圆角、有框/无框分层、全局动态主题 × 同目录独立前缀 `.css` 隔离 | `page-debug` 桌面 + `390×844t` 截图、`meta.json`（含 `advisoryDiagnostics`）、`console.ndjson` |
| 后端六域与三态边界 | 若涉及后端：路由是否落入所属 `crates/api/<domain>`（无域间边），状态变更是否走唯一 `control-plane` 入口，调用终态/事务/交付是否未混同 | 调用链审查、定向 `test-backend.js` target 收据 |
| 反过度防御与可维护性 | 是否混入无职责 `Manager/Wrapper`、层层重复判空、`unwrap_or` 吞错、给旧失效测试留兼容死分支或突破 1500 行/15 文件阈值 | diff 审查、`check-rust-backend` / `repo-hygiene` |
| 真实消费者链路 | 若改动 MCP / OpenAPI / 插件契约 / 动态建模，最终消费者（如 MCP `list → get → call`）是否实际走通 | 端到端契约测试或运行态取证（不以单测内部 helper 替代） |

## Blast Radius Sampling (Before Verdict)

不要只盯住被修改的那几个函数，必须在收口前按影响锥抽查一轮传播边界：

- **改共享组件 / 全局主题 / 第三方 slot 覆写**：抽查其他消费页面，且触碰壳层/slot 时补跑 `check-style-boundary`。
- **改公共 DTO / 认证 session / CSRF / 权限目录**：同时核查 `public` 与 `console` 平面调用方、OpenAPI 合并结果及未授权 403 反例。
- **改 `storage` / migration / `plugin-framework` / `runtime-core` / `orchestration-runtime`**：按高冲击半径核查 `schema-hygiene`、`pagination-hygiene`、删用户历史可读性与插件代际切换隔离。
- **改受管插件或 AI Gateway**：核查插件未持平台 DB/中间件连接、外部 HTTP 走 Host Network Egress，且上游供应商原始状态码与错误扩展字段未被内部日志/归档异常覆盖。
