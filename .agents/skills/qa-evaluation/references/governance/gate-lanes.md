# Multi-Stage Gate Lanes And Cost Funnel

## Purpose

QA 评估先定阶段（Lane），再按**史密斯法则（WSPT：单位时间最大故障检出率 $\max \frac{P_{\text{fail}}(g)}{T_{\text{exec}}(g)}$）**从低成本到高成本逐级推进。严禁把单次任务快验、PR 合入切片与专门会话项目体检混跑成同一套全量脚本。

## Three-Stage Matrix

| 阶段 / Lane | 核心问题 | 允许成本上限 | 数学调度模型 | 停止条件 |
| --- | --- | --- | --- | --- |
| **Stage 1：`Dev Acceptance Gate`**（任务快验） | 当前改动是否闭合原始目标与 AC，是否带坏直接上下游 | 低（默认只跑 $L_0 +$ 差集 $L_1$，必要时单点 $L_2$） | $\text{DiffGap} = \text{Cone}(\Delta) \setminus \bigcup D(e_{\text{valid}})$ → 最小集合覆盖早停 | 目标 AC 与直接 Blast Radius 已有真实非零证据，或受阻项标明 `未验证` |
| **Stage 2：`PR Merge Gate`**（合入切片） | 候选提交是否满足受影响域与四基座合入契约 | 中（优先消费 CI 收据或本地 `level2 --base-ref` 受影响切片） | 门禁依赖 DAG + 偏序吸收剪枝 + 四基座 fast 收据核验 | 足以判定 blocker / warning / advisory，缺失远端收据标 `unavailable` |
| **Stage 3：`Project Health Gate`**（专门会话体检） | 全仓架构/代码健康热区在哪，哪些现有门禁低效或重叠 | 严格分步控本（**本地禁盲跑全仓编译/覆盖率**；本地零编译遥测 + CI 制品 + Top 1–3 只读并发深挖） | H1 全局静态遥测 → H2 风险向量 $R(m)$ 排序选 Top-$K$ → H3 代码审计 + 门禁边际效用 $\text{Utility}(g)$ 评估 | 全维度已完成静态/收据归类，Top-$K$ 热区与低效门禁已给出量化证据 |

## Four-Tier WSPT Execution Funnel ($L_0 \to L_3$)

任何阶段需要本地执行命令时，严格按以下成本阶梯递增；**低阶已发现阻断性错误或已闭合当前风险向量时立即停止，绝不向上升级**：

1. **$L_0$ — 零编译静态扫描与既有收据核验（耗时 $\sim 1\text{–}5\text{s}$）**
   - 先核查 `tmp/test-governance/` 中绑定当前输入未失效的收据（满足 $\text{Cone}(\Delta) \cap D(e) = \emptyset$ 直接复用）。
   - 按变更域选跑纯 Node AST/DDL/目录扫描（`repo-hygiene`、`check-rust-backend`、`pagination-hygiene`、`schema-hygiene`、`i18n-hygiene`、`console-operation-registry-hygiene`、`vite-lazy-deps-gate`）。纯文档/规则/文案改动在 $L_0$ 即刻收口。
2. **$L_1$ — 单编译 Target / 单文件差集补测（耗时 $\sim 10\text{–}30\text{s}$）**
   - 仅针对 `test-driven-development` 尚未覆盖的 AC 缺口或高危边界反例，按单个编译 target 聚批运行一次（如 `test-frontend.js fast <file>` 或 `test-backend.js --workspace --test <target>`）。
3. **$L_2$ — 影响锥切片与单路由真实运行态取证（耗时 $\sim 30\text{–}120\text{s}$）**
   - 仅当触碰共享组件/壳层、认证/CSRF 链路、流式协议或四基座边界时，按需运行受影响基座 `run-fast`、`check-style-boundary`、`page-debug`（桌面 + `390×844t`）或 `api-debug`。同一契约已有可靠集成证据且无运行环境差异时不重复运行。
4. **$L_3$ — 全仓构建、全分片回归与覆盖率归并（耗时 $10\text{–}60\text{min}$）**
   - 包括 `verify-repo.js all / level3`、`verify-ci.js`、`cargo clippy/test --workspace`、`verify-coverage.js`、容器安全扫描。**默认仅由 GitHub Actions / 夜间门禁承接；无用户明确指令，本地任何 QA 阶段均禁止自动拉起 $L_3$**。

## Evidence Reuse & Dynamic Resource Discipline

- **证据失效充要条件**：只有被测代码、fixture、契约预期、依赖或工具链的实际相关集合发生交集（$\text{Cone}(\Delta) \cap D(e) \neq \emptyset$）才使收据失效；切换会话、进入集中 QA 或修改无关模块不触发重跑。Issue Tree 的新 QA 须核实原始收据 SHA 与非零执行用例数，不盲信口头 PASS。
- **动态资源边界**：同一 worktree 同时最多运行一条 Cargo / 构建重进程，复用仓库包装器与本地私有 `.1flowbase.verify.local.json`，不在规则或参数中硬编码机器核数或内存数值。
- **既有债隔离**：`existing-codebase` 默认只把本次引入、本次触发或明确纳入 AC 的失败定为 `Blocking/High`；存量历史 warning 单列汇报，不自动扩大修复范围。
