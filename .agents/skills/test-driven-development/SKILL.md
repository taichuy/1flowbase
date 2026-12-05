---
name: test-driven-development
description: 开发阶段小步数学化单元与边界测试协议。用等价类商集、边界极值、代数/蜕变不变量与朴素真值对拍构造高识错力小单测，控制本地编译运行成本并移交原始证据；正式多阶段验收与项目体检交由 qa-evaluation。
---

# Mathematical Unit And Boundary Verification (Dev Inner Loop)

## Outcome and Scope

本 Skill 专职服务**阶段一：开发内环的小步单元/纯模块/组件边界验证**（实现者视角，拥有业务代码、`_tests` 与 fixture 写权限）。保留 `test-driven-development` 稳定入口名；先红后绿是可选手段，核心目标是**用最少的确定性用例锁住状态空间边界与数学不变量，在秒级～十秒级拿到高识错力反馈**。

- 复用已确认的目标、授权与 AC，不重复审批；仅当业务语义或契约存在未决歧义时回到 `problem-framing`。
- 纯文案、静态视觉微调或生成代码可免写单测，以零编译静态检查或 `page-debug` 快照替代并说明原因。
- 开发内环**严禁默认拉起全仓重型门禁、覆盖率或跨全站回归**；全部独立验收、冲击半径抽查、PR 切片与项目体检统一单向移交 `qa-evaluation`。

## Mathematical Test Construction (4 Laws)

拒绝“复制粘贴十几个相似 happy-path 样例”的低效单测，统一使用原生语言能力（禁引入未授权第三方测试库）按以下四条数学法则压缩用例并拉满识错密度：

1. **等价类商集与拓扑边界（$X / \sim + \partial X$）**
   - 按分支与状态谓词将输入域划分为互不相交等价类 $X = C_1 \sqcup \dots \sqcup C_k$。
   - 用**单个表驱动（table-driven）单测**覆盖每类的 **1 个内部代表元 + 精确边界点 $\partial C_i$**：`0`、空集、`1`、`page_size ± 1`、`i64::MAX` 有符号溢出、流式跨 chunk 占位符切分点、TTL/代际翻转临界点。用 $O(k)$ 行断言取代海量枚举。
2. **代数性质与蜕变不变量（Algebraic & Metamorphic Invariants）**
   - 优先断言普适恒等式，而非脆弱的大段硬编码快照：
     - **幂等律**：$f(f(x)) = f(x)$（reconcile、带幂等键重试、重复事件消费、筛选归一化）。
     - **对偶可逆与切分不变性**：$\text{restore}(\text{mask}(x)) = x$、$\text{decode}(\text{encode}(x)) = x$；流式算子满足任意分块切分下 $\text{Stream}(\mathcal{P}(s)) = \text{Unary}(s)$。
     - **守恒、单调与吸收律**：账务/配额 $\sum \Delta = 0$；单调映射 $x_1 \le x_2 \implies f(x_1) \le f(x_2)$；权限吸收态 $\text{CoreDeny} \otimes v = \text{CoreDeny}$；有向图无环 $\text{CyclicSCC}(G) = 0$。
     - **序保持与原名投影**：输出严格保持声明/拓扑偏序与后端 DTO 字段原名。
3. **小规模朴素真值对拍（Reference Oracle Differential Check）**
   - 实现复杂算法（游标图遍历、区间二分合并、窗口/游标分页、布局碰撞消解、拆包规划）时，在 `_tests` 内写一个 5–15 行零优化的朴素规格函数 $f_{\text{spec}}$，在小规模确定性输入集（如节点数 $|V| \le 6$ 或全部切分下标）上循环断言 $f_{\text{impl}}(x) = f_{\text{spec}}(x)$。
4. **单点变异敏感度与真实消费链（Mutation Sensitivity & Authenticity）**
   - 有效单测必须在目标边界算符翻转（如 `<` 改 `<=`、漏 `scope_id` 过滤、漏空 `OFFSET` 页独立 `COUNT(*)`）时立即红灯。
   - 断言绑定真实领域函数、service/repository 契约或端到端消费者链路（如 MCP 公开 schema → 请求构造 → 业务输出）；严禁用 mock 调用次数、占位符渲染或固定字符串充当业务证据。
   - 新契约确认后直接更新或删除失效旧测试；**严禁为迁就旧无效测试在生产代码写兼容死分支**。

## Risk-Proportionate Layer Selection

| 改动性质 | 开发内环首选最小测试层 | 识错重点 |
| --- | --- | --- |
| 纯领域算法、状态机、算术/区间/图索引 | 所属 crate / package 纯内存单测（毫秒～秒级） | 非法状态不可构造、$\partial X$ 极值、朴素 Oracle 对拍 |
| 缺陷修复 | 最小复现单测（先确认死在目标行为，而非编译/环境报错） | 修复前红灯、修复后绿灯 |
| 跨 DTO / 权限 / 事务 / SQL 迁移边界 | 所属协议域单 target 或隔离 schema PG 定向测试 | 403/veto 拒绝、回滚原子性、唯一/部分唯一约束与分页计数 |
| 前端组件交互、局部状态与主题联动 | `test-frontend.js fast <test-file>` 定向 Vitest | 真实用户可见状态切换、lazy/auth 上下文完整性 |

## Inner-Loop Cost Control and Batching

- **前置零链接静态快检**：改代码后优先跑秒级静态扫描（如 `check-rust-backend`、`pagination-hygiene`、`i18n-hygiene`），编译前先拦低级违规。
- **按编译 Target 聚批，禁碎片化串行拉起**：同一行为族的正反例合并进同一测试模块一次运行；后端先选编译 target（`--workspace --test <target>` 复用预热图，或 `--package <crate> --lib --filter <module>`），**严禁对同一 crate 按单个函数名连续启动多次 Cargo**。
- **单重进程与动态机器预算**：同一 worktree 同时只运行一条 Cargo / 构建命令；统一通过仓库验证包装脚本与本地私有 `.1flowbase.verify.local.json` 动态分配并行度，**不在规则或命令参数中写死 CPU 核数比例或内存 GiB 数值**。
- **零用例与截断防护**：长输出完整写入 `tmp/test-governance/`（禁把测试进程直接管道给 `head` 掩盖退出码或腰斩进程）；测试编译通过但实际执行 `0` 条用例一律视为未验证/失败。资源受阻且范围未变时不盲目重试，记录缺口交下游处理。

## Evidence Handoff

开发完成移交 `qa-evaluation` 时，只附简明原始收据指针：`{SHA/diff, 执行命令与 target, 通过用例数, 耗时, 日志路径}`、关键测试锁定的数学不变量/反例，以及未在开发内环运行的跨模块/运行态范围（不自封最终验收通过）。
