---
memory_type: project
topic: 宿主连接管理与应用认证边界
summary: 已批准平衡方案：服务端连接配置与可达性探测收归 Android 原生宿主，Web 认证启动去宿主化并在 SignInPage 内联承接不可用重试。
keywords: [AuthBootstrap, SignInPage, MainActivity, Connect, ProbeStatus, settings.open, MuMu]
match_when: [维护 Web 认证启动恢复流程或 Android 宿主连接探测与切服入口]
created_at: 2026-12-29 23
updated_at: 2026-12-29 23
last_verified_at: 2026-12-29 23
decision_policy: verify_before_decision
scope: [web/app/src/features/auth, web/app/src/routes/HomeRedirect.tsx, mobile/android]
---

为消除移动端连接配置向 PC / 浏览器端泄漏导致的全屏死页与刷新死循环，用户于 2026-12-29 23 批准平衡方案并在本地完成落地（暂不推送远端，待用户合并）：

- **谁在做什么**：主控 Agent 协同本地 Codex（`gpt-6.3-astra`、`medium`）调整本地 `web/` 与 `mobile/android/`，不动 `api/` 与远端分支。
- **架构边界**：
  - Android 原生宿主（`MainActivity.kt` + `Connect.kt`）负责服务端地址配置、`GET /api/public/auth/login-entries` 并行健康探针与原生失败恢复页（覆盖反代 HTML 200 + API 5xx 盲区）。
  - Web 公共认证启动（`AuthBootstrap.tsx`）保持纯无界面状态水合器，移除全屏阻断页与 `mobile-bridge` 耦合；`HomeRedirect.tsx` 移除服务端设置按钮；冷启动 5xx/断网在 `SignInPage` 内联提示并原地重试，保留原业务 URL 且不清 Cookie，不阻断 `/mcp/authorize`。
  - 保留仅在 `FlowbaseAndroid/2` 渲染的 `MobileProfile.tsx`（`/me`）内「服务端设置」入口与既有 `@1flowbase/mobile` 契约，避免扩大破坏面。
- **状态**：本地前端单测、Kotlin 单测、Debug APK、PC/移动浏览器 Playwright 及 MuMu 模拟器 0 全链路 Mock 验证均已通过，待用户与远端分支合并推送。
