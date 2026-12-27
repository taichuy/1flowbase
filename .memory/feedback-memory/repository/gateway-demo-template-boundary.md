---
memory_type: feedback
feedback_category: repository
topic: Gateway Demo 模板改动边界
summary: Route 模板对齐后台时只改模板及对应 MCP 区块，底座只读。
keywords: [gateway-demo, route, 模型供应商]
match_when: [Gateway Demo 页面同步后台功能]
created_at: 2026-12-27 22
updated_at: 2026-12-27 22
last_verified_at: 2026-12-27 22
decision_policy: direct_reference
scope: [applications-demo/@taichuy/gateway-demo]
---
## 规则
仅修改模板与对应 MCP 页面区块，未经另行明确授权不改底座源码。
## 原因
用户明确这是模板，后台实现仅作为对齐参照，不能让模板更新影响宿主。
## 适用场景
Gateway Demo 的 Route 页面调整和发布。
