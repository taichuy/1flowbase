---
memory_type: feedback
feedback_category: repository
topic: 基础镜像更新
summary: 优先让兼容标签随打包刷新，不另建升级流程。
keywords: [Docker, Node]
match_when: [基础镜像升级策略]
created_at: 2026-12-14 22
updated_at: 2026-12-14 22
last_verified_at: 2026-12-14 22
decision_policy: direct_reference
scope: [docker]
---
规则：复用上游兼容标签和现有拉取机制。
原因：额外管理流程增加复杂度和出错机会。
适用场景：日常容器基础环境更新，不替代具体安全风险评估。
