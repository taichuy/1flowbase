---
title: "共享权限域不共享可配置 console route 的 operation ID"
memory_type: feedback
feedback_category: repository
created_at: "2026-12-11 21"
updated_at: "2026-12-11 21"
decision_policy: direct_reference
status: active
tags: [permissions, console, route-assembly]
---

- 规则：可配置操作从 route owner 起即使用独立 operation ID；复用删除权限域时共享 authorization profile 和资源动作，而不是把不同 method/path 绑定到同一个 operation ID。
- 原因：用户明确要求 route assembly 本身遵守 `api/AGENTS.md` 的一对一约束，不依靠后续展开修正重复注册。
- 适用场景：console 可配置路由扩展，尤其是应用删除、停止回收与继续回收的授权注册。
