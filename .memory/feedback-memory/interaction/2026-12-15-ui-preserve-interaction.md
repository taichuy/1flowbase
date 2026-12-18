---
memory_type: feedback
feedback_category: interaction
topic: 视觉优化保留原交互
summary: 不把视觉或性能优化当成替换控件、重排任务顺序的授权。
keywords: [frontend, UI, 交互]
match_when: [前端视觉优化, 加载优化]
created_at: 2026-12-15 09
updated_at: 2026-12-15 09
last_verified_at: 2026-12-15 09
decision_policy: direct_reference
scope: [web/]
---
规则：未明确授权时保留控件类型、操作入口和任务顺序。
原因：系统监控的环形表被换成横条、进程树被下移，破坏了用户熟悉的工作流。
适用场景：前端美化、密度调整、动效或数据加载优化。
