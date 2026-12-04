# Repository Quality Gates: Cost, Utility And Subsumption Map

## Why Gates Must Be Pruned Before Running

仓库门禁随历史演进积累了二十余个入口。直接平铺运行会导致**同包重复拉起进程、子集门禁与超集门禁叠跑、局部改动触发全仓脚本套件**。QA 选择命令前必须先查下表的**耗时阶梯、独特拦截价值与偏序吸收关系（$g_1 \prec g_2$）**。

## Subsumption Pruning Laws ($S(g_1) \subseteq S(g_2) \implies \text{Skip } g_1$)

当同一轮已运行或已有右侧超集门禁的有效收据时，**严禁再重复运行左侧被吸收门禁**：

1. `tooling.js check-rust-backend` $\prec$ `test-backend.js`（默认）及 `verify-backend.js all`；传 `--skip-static-gate` 时只复用已有同输入静态收据。任意指定测试目标不能据入口名推断已被 workspace 配置覆盖。
2. `cli/quality/test-contracts.js` $\prec$ `verify-repo.js frontend-pr` $\prec$ `verify-repo.js level2`（前端命中时已内含共享契约测试，禁止同轮叠跑）。
3. `repo-hygiene` + `i18n-hygiene` + `pagination-hygiene` + `vite-lazy-deps-gate` + `check-rust-backend` + `verify-backend fmt` $\prec$ `verify-repo.js level1`（`level1` 另含路由与定向脚本测试；跑了 `level1` 就不要再拆开单跑这 6 项；反之只改单文件文案只需单跑 `i18n-hygiene`，不必拉起整条 `level1`）。
4. 多次 `cargo test -p <same-crate> <filter_i>` $\prec$ **单次编译 target 聚批执行**（同 crate 多过滤词拆成多条进程会重复解析构建图与串行等待锁；例如 `backend-consistency` 属于 CI 保护性聚合检查，日常本地验收优先按单个 `--test <target>` 或单包合并过滤一次跑完）。
5. `verify-repo.js all` + `verify-coverage.js all` $\equiv$ `verify-repo.js level3`（即 `verify-ci.js`，属 $L_3$ CI 专属总门禁，本地日常与专门体检会话均不默认运行）。

## Gate Catalog By Cost Tier & Unique Value

| 阶梯 | 命令入口 | 典型耗时级 | 独占拦截的真实问题（Unique Value） | 何时选跑 / 何时跳过 |
| --- | --- | --- | --- | --- |
| $L_0$ | `node scripts/node/tooling.js gate-router [--staged]` | $\sim 1\text{s}$ | 计算变更文件命中的精确后端分片与四基座集合 | 不确定 diff 影响面时先跑它做剪枝导航；纯建议不代替执行 |
| $L_0$ | `node scripts/node/tooling.js repo-hygiene` | $\sim 2\text{s}$ | 未授权 `reqwest::Client`、`@field-contract-compat` 追踪、`.only`/弱断言、1500 行/15 文件目录压力 | 改共享契约、新增文件/目录或做项目体检 H1 遥测时单跑 |
| $L_0$ | `node scripts/node/tooling.js check-rust-backend` | $\sim 2\text{s}$ | 生产 Rust `unwrap/panic/dbg/todo`、敏感字段 `Serialize`、敏感日志、async 阻塞调用及 SHA256 锚点校验 | 仅做零编译 Rust 静态快检或体检遥测时跑；若紧接着要跑 `test-backend.js` 则跳过 |
| $L_0$ | `node scripts/node/tooling.js pagination-hygiene` | $\sim 1\text{s}$ | `unwrap_or(len)` 伪造分页总数、手写溢出 offset、空 `OFFSET` 页窗口 `COUNT(*) OVER()` 归零、前端无总数表格误开数字分页 | 涉及列表查询、SQL 分页或表格分页组件时必跑 |
| $L_0$ | `node scripts/node/tooling.js schema-hygiene` | $\sim 2\text{s}$ | PostgreSQL 表主键、owner 外键、`scope_id` 时序索引、部分唯一索引谓词与系统表列篡改 | 触碰 `migrations/*.sql` 或数据建模物理表契约时跑 |
| $L_0$ | `node scripts/node/tooling.js i18n-hygiene` | $\sim 2\text{s}$ | `zh_Hans/en_US` 缺失、非法 key、重复翻译向量与 `unused-i18n-key` | 触碰多语言 JSON 或前端文案 key 时单跑 |
| $L_2$ | `node scripts/node/verify.js console-operation-registry-hygiene` | 取决于 Cargo 编译缓存 | `/api/console/*` 单接口权限映射、悬空 owner 与 catalog 静态英文摘要完整性 | 新增/修改后台设置接口或角色权限目录时跑 |
| $L_0$ | `node scripts/node/verify-repo.js level1` | $\sim 10\text{–}25\text{s}$ | 一次性串联上述核心静态卫生检查 + `vite-lazy-deps-gate` + `rustfmt --check` | 跨前后端混合改动提交前快检；纯局部文案/单文件小改优先跑上表对应单项 |
| $L_1$ | `node scripts/node/test-frontend.js fast <test-file>` | $\sim 5\text{–}20\text{s}$ | 单个前端页面/组件/纯数学模型的行为回归 | Stage 1 前端局部改动首选（避免无参数跑全套） |
| $L_1$ | `node scripts/node/test-backend.js --workspace --test <target> [--filter ...]` | $\sim 10\text{–}45\text{s}$（热缓存） | 复用 workspace 预热图执行指定集成 target，并强验执行用例数 $>0$ | Stage 1 后端路由/装配契约验证首选；域内纯单测改用 `--package <domain-crate> --lib --filter ...` |
| $L_2$ | `node scripts/node/cli/quality/test-contracts.js` | $\sim 15\text{–}30\text{s}$ | 前后端共享 DTO、provider 消费者与样式边界消费者契约 | 改共享 DTO 但未跑 `frontend-pr / level2` 时单补 |
| $L_2$ | `node scripts/node/tooling.js check-style-boundary component\|page\|file ...` | $\sim 15\text{–}40\text{s}$ | 共享壳层或第三方组件 slot 覆写对声明属性与关联场景的破坏 | 仅当触碰全局/壳层样式或 `.ant-*` 显式 slot 覆写时跑；页面隔离 `.css` 自管局部布局无需跑 |
| $L_2$ | `node scripts/node/tooling.js page-debug` / `api-debug` | $\sim 5\text{–}20\text{s}$ | 真实认证态页面双视口渲染（含 `advisoryDiagnostics` 溢出/遮挡/小字号）与带 CSRF 的受保护 API 响应 | UI 可见变更或需核实真实运行环境/鉴权链路时按需单点执行 |
| $L_2$ | `node scripts/node/tooling.js foundation-contracts run-fast --foundation <id> --candidate-sha HEAD` | $\sim 30\text{–}180\text{s}$ | 四大基座（`ai-gateway`、`mcp-gateway`、`application-backend`、`native-react`）核心契约防漂移收据 | 命中对应基座核心路径且需候选收据时单选对应 `<id>` 执行 |
| $L_2$ | `node scripts/node/verify-repo.js level2 --base-ref <full-sha>` | $\sim 2\text{–}8\text{min}$ | 按 branch diff 自动裁剪前后端 `check` 分片与命中的基座 fast pack | Stage 2 本地模拟 PR 影响切片时使用 |
| $L_3$ | `verify-repo.js all / level3`、`verify-backend.js all`、`verify-coverage.js` | $15\text{–}60\text{min}$ | 全仓 Clippy、全分片 Nextest、History/Seed 专项与 4 分片覆盖率归并 | **仅限 GitHub Actions / 发版门禁**，或用户明确点名在本地执行 |

## Non-Zero Execution & Rule Evolution Invariants

- **零用例即失败**：任何行为测试或覆盖率子命令若编译成功但实际运行通过用例数为 `0`（如模块迁移后旧 filter 落空、全被 ignore），一律判定门禁失败；清理命令（如 `llvm-cov clean`）单独归类，不伪造测试计数。
- **门禁自身必须受审**：新增或保留任何自动化门禁，必须说清**独占拦截的真实故障模式（$\text{UniqueFailures} \neq \emptyset$）、合法反例（防误伤文档/局部改动）、耗时阶梯与所属阶段**；无法证明边际收益高于维护与等待成本的门禁，进入合并或下线候选。
