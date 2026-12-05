# Dedicated Project Health & Gate Utility Audit (Stage 3)

## Design Goal For Dedicated Sessions

当用户**专门开启一个独立会话进行项目质量体检**时，核心痛点是“本地跑全仓门禁太慢太重、19 个维度平铺漫游抓不住重点、大量既有门禁不知是否真的有用”。本清单将项目体检收敛为**本地零重编译的三步定量漏斗**，默认只输出诊断与治理建议，不直接修改代码或删除资产。

## Three-Phase Budgeted Audit Funnel

### Phase H1: Zero-Build Global Telemetry & Receipt Harvest ($\le 30\text{s}$)

1. **对齐记忆与当前基线**：按预算读取 `.memory/AGENTS.md`、`.memory/user-memory.md` 及相关有效记忆，锁定当前分支与目标 commit SHA。
2. **采集远端与现成收据（禁在本地盲跑 `verify-ci` / 全仓 Cargo）**：读取最近一次 GitHub Actions 门禁结论与本地 `tmp/test-governance/*.json` 现有报告（标注每份产物的生成时间与绑定 SHA）。
3. **运行毫秒～秒级零链接静态遥测**（仅在现有报告缺失或过期时补跑）：
   - `node scripts/node/tooling.js repo-hygiene`（大文件/大目录压力、`@field-contract-compat`、弱断言、禁止构造点）
   - `node scripts/node/tooling.js check-rust-backend`（Rust 逃逸宏、敏感泄漏、阻塞 IO、失效 baseline 锚点）
   - `node scripts/node/tooling.js pagination-hygiene` & `i18n-hygiene`
   - `node scripts/node/cli/hotspot-review.js`（近阶段高频反复修改文件与预防归因）

### Phase H2: Risk Vector Ranking & Top-$K$ Orthogonal Deep Dive ($K \in [1, 3]$)

用 H1 遥测数据对模块/子系统计算归一化风险得分，**拒绝无重点地通读全仓代码**：

$$R(m) = \widehat{\text{Churn}}(m) + \widehat{\text{BlastRadius}}(m) + \widehat{\text{StaticDebt}}(m) + \widehat{\text{UnverifiedSeam}}(m)$$

- **只选得分最高且彼此正交的 Top 1–3 个高危域**（结合上轮体检记录做轮转，避免每次重复看同一正常模块）。
- 可并发派发 **1–3 个 `fork_turns=none` 只读审计 subagent**，按 [code-audit-model](../audit/code-audit-model.md) 只加载命中的专项卡（数据库/`ephemeral`、算法/状态机/并发、日志与可观测性、测试资产、四基座缝隙），逐条验证 `Finding = Rule ∧ Evidence ∧ Impact ∧ LegalNegativeChecked`（反例限真实可达输入，禁人造宿主极端故障 mock）。
- 需要抽查关键页面真实体验时，仅对选定热区的代表性路由用 `page-debug` 抓双视口快照，不扫全站路由。

### Phase H3: Dual Output — Code Health + Gate Marginal Utility Audit

专门体检会话必须同时回答**“业务与架构哪里有隐患”**以及**“现有门禁与测试资产哪些低效冗余”**。对门禁脚本与测试集计算边际效用：

$$\text{Utility}(g) = \frac{|\text{UniqueFailures}(g) \setminus \bigcup_{h \neq g} \text{Failures}(h)| \times \text{Severity}(g)}{T_{\text{wall}}(g) + C_{\text{maint}}(g) + \text{Flake}(g)}$$

重点揪出以下三类门禁/测试负债并列入瘦身建议（遵循 [test-asset-lifecycle](../audit/test-asset-lifecycle.md)，确认前不擅自删改）：

1. **零独占覆盖门禁（$|\text{UniqueFailures}(g)| = 0$）**：检查范围已被更快或更权威门禁 100% 吸收，却仍在独立占用编排链路。
2. **串行碎片化慢门禁（高 $T_{\text{wall}}$）**：对同一 Cargo 包或同一测试集按过滤词拆成多次串行子进程启动、重复锁等待或拉起无关脚本全集。
3. **高维护低识错资产（高 $C_{\text{maint}}$ / `Flake`）**：锁定实现细节而非契约不变量、过期 `@field-contract-compat` 兼容分支、失效 SHA256 baseline 条目或长期 `skip/todo`。

## Six Macro Dimensions For Health Matrix

将历史散乱维度收敛为 6 个正交主轴填入报告覆盖矩阵（对照最新唯一真值源，不照搬过期 spec）：

| 主轴 | 核验核心（单向引用最新真值） |
| --- | --- |
| 1. 前端视觉与隔离边界 | 对照 `DESIGN.md` 与 `frontend-development`：全局动态主题 × 页面同目录 `.css` 隔离、有框/无框层级、导航同源与双端实渲染 |
| 2. 后端协议六域与调用内核 | 对照 `api/AGENTS.md` 与 `backend-development`：`crates/api` 六域无横向边、冻结计划与三态独立、DTO 原名与上游报错保真 |
| 3. 状态、存储热冷与数据安全 | 唯一状态写入口、`ephemeral` 约 `5m` 可重建热数据 vs PG 主库真值、`scope_id` 与 `schema/pagination-hygiene` 合规 |
| 4. 底座、受管插件 v2 与基座缝隙 | 底座/SDK 吸收协议复杂度、受管 `managed_service` 免重启代际与零信任 Host Service、四基座契约闭合 |
| 5. 可维护性与反过度防御 | 空转 `Manager/Wrapper`、层层吞错 `unwrap_or`、1500 行/15 文件压力与高频 churn 预防闭环（输出下次 AI 防错规则补丁点） |
| 6. 测试与门禁投资回报率（ROI） | 关键路径数学不变量覆盖缺口 vs 低效重复门禁/测试资产的合并与提速建议 |
