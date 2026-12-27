---
title: "个人授权入口应显示已保存连接与下一步"
memory_type: feedback
feedback_category: repository
created_at: "2026-12-20 22"
updated_at: "2026-12-20 23"
decision_policy: direct_reference
status: active
---
- 规则：管理员在同一页面可连接多个 Cloudflare 账号。逐个账号配置、直接跳转外链登录、返回保存是一条流程，不另建认证记录。细粒度权限管理留待后续，保留既有安全边界。
- 原因：用户明确纠正，单次操作是指每个账号一步发起连接，不是只能绑定一个账号，也不是先全局配置再新增认证。
- 适用场景：Cloudflare Connect 管理员交互设计，不代表允许删除旧配置或放宽现有权限。
