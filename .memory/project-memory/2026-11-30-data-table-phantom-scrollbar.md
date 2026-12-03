---
memory_type: project
topic: 共享 DataTable 的 1px 内层滚动条
summary: 用户批准在共享 DataTable 的 Ant Design 适配层消除阴影伪元素导致的 1px 溢出，保留正常表内滚动。
keywords:
  - DataTable
  - 双滚动条
match_when:
  - 排查共享 DataTable 的竖向溢出、滚轮归属或升级 Ant Design Table 样式
created_at: 2026-11-30 11
updated_at: 2026-11-30 11
last_verified_at: 2026-11-30 11
decision_policy: verify_before_decision
scope:
  - web/app/src/shared/ui/data-table
---

2026-11-30，用户确认由本次 Codex 在共享 DataTable 的 `section` slot 将边缘阴影伪元素的 `bottom` 对齐至 `0`，不改设置壳层、不隐藏滚动条、不新增滚动模式。目标是去除隐私脱敏页的内层 1px 滚动范围，让设置内容区直接响应滚轮，同时保留受限表格的双轴滚动。本轮完成，无额外截止日期。Playwright + 本机 Chrome 已验证真实页面与受限尺寸反例；后续升级时重新检查浏览器布局，不把本记录当作当前运行态证明。
