---
memory_type: feedback
feedback_category: interaction
topic: 续跑用户既有长任务时保留原提示词原文并挂载定时巡检
summary: 在解决前置底座阻塞后指挥远端 Codex 续跑门禁或长时治理任务时，必须原样沿用用户原本的完整提示词，不得擅自删减完成定义或改写提示词；同时应挂载定时任务定期核查执行轨迹是否符合预期并在偏离时纠偏。
keywords:
  - codex-commander
  - prompt
  - schedule
  - quality-gate
  - monitoring
match_when:
  - 指挥远端 Codex 续跑或重派用户已编写好长提示词的自主任务
  - 需要监控长时自主门禁治理会话是否偏离预期
created_at: 2026-12-03 10
updated_at: 2026-12-03 10
last_verified_at: 2026-12-03 10
decision_policy: direct_reference
scope:
  - .agents/skills/codex-commander
  - user interaction
  - execution flow
---

# 续跑用户既有长任务时保留原提示词原文并挂载定时巡检

- **规则**：当用户已有完整的长时任务提示词（如门禁集中治理 A/B/C 与 a–e 指标完成定义），在前置底座优化完成后交由远端 Codex 续跑时，必须原封不动使用用户的原提示词发起会话（已有前置进展通过 git 提交与 `progress.md` 承接），并配置 `schedule` 定时巡检任务核查执行进度、资源合规性与策略方向。
- **原因**：擅自把原提示词裁剪成简化版 Packet 会丢失用户要求的门禁台账、欠账台账、业务瘦身、a–e 实测指标与独立复查等完整交付项；而缺乏定时巡检则无法及时发现模型空等 CI、净减少停滞或偏离预期。
- **适用场景**：所有通过 `codex-commander` 续跑、转派或接力用户既有长提示词任务的编排场景。
