---
title: "区分废弃的 chatgpt-codex 供应商插件与 Codex 客户端"
memory_type: feedback
feedback_category: repository
created_at: "2026-12-29 10"
updated_at: "2026-12-29 10"
decision_policy: direct_reference
status: active
tags: [ai-gateway, provider, codex]
---

- 规则：网关排查中不将已废弃的 `chatgpt-codex` 供应商插件单独作为修复目标或验收阻塞项。真实 Codex 客户端与当前使用的供应商仍按任务要求验证。
- 原因：用户在供应商矩阵排查时明确指出该插件已经废弃，无需跟进。
- 适用场景：AI Gateway 多供应商回归、故障归因和验收范围选择。若用户明确要求维护该插件，以当前任务为准。
