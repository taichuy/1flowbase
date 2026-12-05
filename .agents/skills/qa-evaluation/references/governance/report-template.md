# QA Report Templates (Stage-Matched)

根据当前 QA 阶段选择对应模板：**Stage 1 日常任务快验使用轻量紧凑模板**（拒绝大段空填表格）；**Stage 2 合入核验与 Stage 3 专门会话项目体检/代码审计使用完整审计模板**。

---

## Mode A: Compact Template (`Stage 1: Dev Acceptance`)

日常开发完成后的快速独立验收只输出以下 4 节：

1. **Verdict & Scope**：`PASS / FAIL / PARTIAL (含未验证)`；候选 SHA/diff、复用的开发收据及本轮补跑的 $L_0/L_1/L_2$ 命令与耗时。
2. **AC & Blast Radius Settlement**：逐条列出目标/AC 结论（`green / red / 未验证`）、关键证据指针与上下游消费者抽查结果。
3. **Findings & Warnings**（无则写 `None`）：区分本次引入的 `Blocking/High/Medium` 与存量 `Low warning`，注明位置、证据与修正方向。
4. **Uncovered / Residual Risks**：因环境或成本边界未跑的项及原因（绝不把未运行项写成通过）。

---

## Mode B: Full Audit & Health Template (`Stage 2 PR Merge` / `Stage 3 Project Health`)

### Scope & Gate Lane

- 当前评估阶段与触发原因：
- 评估范围与目标分支 / 候选提交：
- 资源边界、WSPT 早停点与已剪除的子集门禁：
- 已采信收据 / 已运行命令（含各自耗时）：
- 未运行范围与原因：

### Foundation Contract & Coverage Matrix

- 命中的四基座与 candidate-bound receipt 状态（`passed / failed / warning / unavailable`）：
- 六大健康主轴覆盖矩阵（`Project Health` 必填：维度、证据、结论、本轮 Top-$K$ 深挖热区）：

### Acceptance Point Settlement

| 编号 | 结论 | 证据（命令 / 收据 / 截图 / 代码位置） | 残余风险 |
| --- | --- | --- | --- |
| AC-001 | green / red / 未验证 | | |

### Code Audit Evidence

每条审计结论必须完整绑定以下真伪核验要素：

- Candidate identity：commit / branch / dirty diff / receipt candidate
- Artifact freshness：generated_at / candidate SHA / environment / stale or current
- Rule：命中的明确架构/契约规则或不变量
- Evidence：文件、调用链、运行路径、fixture、日志、SQL 计划或 artifact
- Impact：当前可观察影响与 blast radius
- Legal negative：已排除的合法反例及不适用原因
- Severity：`Blocking` / `High` / `Medium` / `Low warning` / `Advisory`
- Unverified：缺失证据、环境限制与结论降级边界
- Authorization：只报告 / 已获授权修复 / 需新立 Issue

### Gate Marginal Utility & Consolidation (Required For Stage 3)

| 门禁 / 测试资产 | 实测或收据耗时 $T_{\text{wall}}$ | 独占拦截价值 vs 重叠源 | 效用结论（保留 / 聚批提速 / 吸收合并 / 降级候选） |
| --- | --- | --- | --- |
| `<gate_or_suite>` | | | |

### Findings, Warnings & Prevention Layer

- **Findings**（按 `Blocking → High → Medium` 排序，含位置、Rule、Evidence、Impact、Legal negative 与修正方向）
- **Warnings**（存量治理债、`@field-contract-compat` 到期追踪、动态保留 i18n key 等，注明修改授权状态）
- **Prevention Layer**（针对高频 churn，指出应沉淀到哪个 `skill`、`AGENTS.md` 或 $L_0$ 静态门禁的前置判断点）
- **Context Capsule & Uncovered Risks**（`Built / Lives in / Decisions / Extend from` 及未覆盖风险）
