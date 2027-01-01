---
memory_type: feedback
feedback_category: interaction
topic: APP 连接配置归属
summary: 服务器连接配置属于 APP 宿主，普通浏览器走 PC Web 认证流程。
keywords: [Android, Web, 连接配置]
match_when: [认证启动失败或服务器配置入口设计]
created_at: 2026-12-29 22
updated_at: 2026-12-29 22
last_verified_at: 无
decision_policy: direct_reference
scope: [认证启动, APP 宿主]
---
## 规则
不要按移动布局判断宿主，业务页面不负责 APP 环境配置。浏览器访问应回归标准 Web 入口。
## 原因
用户明确纠正：不能让普通 Web 被 APP 重连流程阻断。
