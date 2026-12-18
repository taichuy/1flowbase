---
title: Agent Logs 二级对话保持一条消息一个气泡
memory_type: feedback
feedback_category: interaction
created_at: "2026-12-17 09"
updated_at: "2026-12-17 17"
decision_policy: direct_reference
---
- 规则：二级会话保持一条消息一个气泡，不在每轮首条消息头插入指令折叠面板和工具栏。
- 原因：重复控件挤占窄栏，打断问答，容易把系统指令误认为用户发言。
- 适用：Agent Logs 运行详情的二级消息展示与验收。
- 纠正：系统、开发者和上下文消息直接复用 Agent Flow 原有系统气泡，不另做标题、边框或内部滚动区域；用长 Markdown 验证。
- 运行详情首次加载时，在面板外层覆盖居中遮罩，不插入占位行或挤压原有布局。
