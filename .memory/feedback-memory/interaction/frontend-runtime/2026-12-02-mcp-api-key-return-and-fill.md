---
title: MCP 创建 API Key 流程使用返回与回填
memory_type: feedback
feedback_category: interaction
created_at: "2026-12-02 17"
updated_at: "2026-12-02 18"
decision_policy: direct_reference
scope: MCP client configuration API Key creation
---
- 规则：MCP 配置内发起 API Key 创建时，保留 MCP 弹窗在底层，把创建与结果弹窗盖在 MCP 弹窗上方（不内嵌、也不关闭底层），复用完整表单、校验和权限约束，不另做仅名称的简化表单；创建结果提供「返回」和「回填」，不使用「取消」表达返回。
- 原因：成功后 Key 已创建，「取消」容易让人以为能撤销；返回与回填应明确区分是否带回新 Key。
- 适用场景：MCP 客户端配置弹窗内创建 API Key 的交互，不推广到其他创建流程。
