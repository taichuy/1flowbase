---
memory_type: feedback
feedback_category: repository
topic: Umami 人用报表、Agent 用专属 MCP
summary: 只提供接口和连接表单不等于完成 Umami 后台；报表 GUI 与受管 MCP 共用插件能力。
created_at: 2026-12-13 15
updated_at: 2026-12-13 15
last_verified_at: 2026-12-13 15
decision_policy: direct_reference
scope: [Umami插件, 1flowbase-official-plugins]
---

- 规则：用户确认人从原生 GUI 查看报表与监控，Agent 按需发现、调用插件激活时注册的单个受管 MCP 实例。GUI 不绕行 MCP。
- 原因：接口覆盖率不能替代人实际看数据、筛选和下钻的体验。
- 适用场景：Umami 后台设计和验收，分别核对实际页面与 MCP 调用。此记录不授权新增写权限或自动调度。
