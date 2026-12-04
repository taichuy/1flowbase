# Design Rules

## Goal

把必要复杂度放到最理解业务语义、最靠近变化源的模块；用成熟数学关系、数据结构与宿主原生机制消除临时分支、魔数补丁、包装层和重复防御。

## Gate

方案新增公共抽象、接口、flag、通用 helper、重复校验、pass-through，或实现中出现第 3 个临时 `if-else` 补丁、魔数阈值、状态布尔组合爆炸时检查本文件。命中停止信号后，先做最小收敛设计，再进入 issue 或实现。

## Core Modularity Rules

1. **Use domain names.** 名称描述具体对象或动作；避免让 `data`、`result`、`handler`、`manager`、`process`、`utils`、`helper`、`*_impl` 承担领域语义。
2. **Validate at system edges.** 在 API、表单、外部协议、存储或插件边界校验；内部依赖明确 invariant，不散落重复防御。
3. **Keep interfaces narrow and implementations deep.** 公共入口保持简单，把状态判断和协议细节收敛在实现内部；不新增只转发参数的层。
4. **Model real variation explicitly.** 不用 bool / flag 为公共 API 增加特殊行为；真实差异使用独立概念、方法、状态或入口表达。UI 的 `open`、`disabled`、`loading` 等自然状态不受此限制。
5. **Abstract after evidence.** 只有重复语义、稳定 invariant 或外部依赖边界已经出现时才抽象；不为“以后可能复用”提前创建 wrapper、adapter 或 manager。
6. **Comment decisions, not syntax.** 注释记录原因、约束、外部要求或舍弃方案，不复述代码。

## Universal Computational & Mathematical Framing

数学不是固定公式清单，而是面对任意新问题时的**第一性原理压缩工具**：

1. **State, Domain & Invariant Extraction**：先提取真正变化的状态变量 $x \in X$、输出域 $Y$ 与不可违反的不变量 $I(y)$（有界性 boundedness、单调性 monotonicity、无环性 acyclicity、幂等性 idempotency、守恒性 conservation、可读对比度下界）。
2. **Isomorphic Mechanism Mapping**：按问题结构映射到成熟数学结构、算法或数据结构，不堆叠临时规则：
   - **区间、比例与连续尺度** → `Affine / Monotonic Mapping & Clamping`（$\text{clamp}(x, a, b)$、分段单调映射、比例归一化）。
   - **空间几何、命中与防重叠** → `Stable-Domain Projection & Bounding Volume / MTV`（在未变形原定义域上计算命中防正反馈震荡；包围盒碰撞 + 最小平移向量消解）。
   - **连续运动、平滑与物理反馈** → `Damped Dynamical System & Parametric Curves`（指数阻尼 $v_{t+1}=\gamma v_t$、弹簧振子、Bezier / 样条曲线）。
   - **依赖、编排、状态与权限** → `Set Algebra, Quotient Graph & Deterministic FSM / DAG`（集合交并差、商集等价类 $Q = G/\sim$、拓扑序、Tarjan SCC 无环门禁、有限状态机）。
   - **资源调度、大集合、分片与缓存** → `Utility-Tiered SPT, Sliding Window, Deterministic Hashing & TTL`（最短处理时间优先、滑动窗口视口区间、确定性哈希分桶、短期可重建热缓存 vs 数据库索引按需查）。
3. **Occam's Razor & Native Priority**：若宿主原生机制（前端 CSS Normal Flow / Flex / Grid / `clamp()`，后端 Rust 类型系统 / 标准库容器，数据库 PostgreSQL 约束与索引）本身就是该不变量的最简表达，直接采用原生声明并停止；严禁为“套用数学”硬造冗余计算层或引入未授权第三方依赖。
4. **Boundary & Invariant Verification**：直接针对定义域极值（`0`、空集、上下界、并发重入、环路反例）建立可验证断言。

## Stop Signals

- 新增抽象却说不清 owner、invariant 或隐藏了什么复杂度。
- 单个特殊 case 迫使多个调用方增加分支或兼容约定。
- 同一校验、fallback 或状态判断开始在内部路径重复。
- 新层只改名或转发参数，没有承担领域责任。
- 正在用魔数补丁或自定义临时规则替代成熟数学关系、算法、数据结构或宿主原生约束。

## Blocked Output

三句以内说明触发的规则、复杂度如何扩散，以及更小 redesign。证据不足时回到需求对齐，不用抽象原则压过代码事实。
