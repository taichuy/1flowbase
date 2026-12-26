---
memory_type: project
topic: 站内通知改为纯按需拉取并下线 SSE 长连接
summary: 用户确认不需要站内通知的持久 SSE 长连接，改为页面加载/刷新、打开收件箱、切回前台与操作后按需拉取，前后端同步清理。
keywords: [notifications, sse, pull, api, frontend]
match_when: [修改站内通知拉取、未读数刷新或通知接口契约]
created_at: 2026-12-26 23
updated_at: 2026-12-26 23
last_verified_at: 2026-12-26 23
decision_policy: verify_before_decision
scope: [web/app/src/features/notifications, web/packages/api-client/src/console/notifications, api/crates/api/console-interaction/src/routes/notifications, api/crates/control-plane/src/notifications]
---

用户明确决定站内通知不维护持久 SSE 长连接（避免公网反代缓冲、HTTP/1.1 连接占用与移动端休眠半开连接复杂度），统一改为按需 HTTP 拉取（页面加载/刷新、打开消息入口、切回前台、手动刷新与写操作后），并前后端同步下线 `/api/console/notifications/events` 与 `NotificationEventHub`。
