---
title: "GitHub 定时同步故障排查的 Cron 边界"
memory_type: feedback
feedback_category: scope
created_at: "2026-12-06 00"
updated_at: "2026-12-06 00"
decision_policy: direct_reference
status: active
---

在排查 Gateway 应用 `01a19542-f73a-73cc-a7cb-90c8af254bf9` 向 2demo 同步七张 GitHub 表时，用户明确说明每 30 分钟触发是他手动调整的。应用描述和旧节点标题中的每日 06:30 仅是历史信息。修复该工作流的同步故障时保留现行 Cron，除非用户另行要求修改。此边界仅适用于该应用。
