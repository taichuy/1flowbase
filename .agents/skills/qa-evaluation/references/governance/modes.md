# QA Evaluation Modes

## Mode Selection Matrix

| 模式 | 对应阶段 | 何时进入 | 必需输入 | 默认执行策略 |
| --- | --- | --- | --- | --- |
| `task mode` | Stage 1：`Dev Acceptance Gate` | 单任务完成自检、局部功能验收、Issue Tree 冻结后的集中 QA | 原始目标、改动范围/diff、AC、开发期原始测试收据 | 核验开发收据 → 跑命中域 $L_0$ 静态扫描 → 仅补差集 $L_1/L_2$ → 紧凑报告早停 |
| `PR gate mode` | Stage 2：`PR Merge Gate` | 用户要求 PR 合入评估、`level2` 切片检查或解读 GitHub Actions 结果 | 候选分支/SHA、Actions run / artifact 或 `level2 --base-ref` 计划 | 按门禁 DAG 与吸收剪枝表解读收据，先归因上游 tooling 再看下游业务 |
| `project evaluation mode` | Stage 3：`Project Health Gate` | 用户专门开启新会话要求“项目质量体检 / 全仓代码审计 / 门禁清理评估” | 目标分支/SHA、`.memory`、近期 CI 收据与静态治理报告 | **禁本地盲跑全仓重门禁**；走 H1 零编译遥测 → H2 Top 1–3 热区并发只读深挖 → H3 代码健康 + 门禁效用双报告 |

## Execution Boundaries

- 默认进入 `task mode`；`PR gate mode` 与 `project evaluation mode` 仅在用户明确要求时启动。
- 推荐在独立新会话（或 `fork_turns=none` subagent）运行 QA，消除实现者路径依赖带来的宽容偏置；在原开发会话自检时须主动审查“测试是否照抄实现”。
- 遇到具体前后端设计或契约规则判断时，单向查核唯一真值源（前端查 [DESIGN.md](../../../../../DESIGN.md) 与 `frontend-development`；后端查 [api/AGENTS.md](../../../../../api/AGENTS.md) 与 `backend-development`），不在 QA 模式内重新发明规范。
