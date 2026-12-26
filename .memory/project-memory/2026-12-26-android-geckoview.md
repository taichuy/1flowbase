---
memory_type: project
topic: Android 宿主内核与协议
summary: 已批准内置 GeckoView 162 并沿用现有终端和桥接协议。
keywords: [GeckoView, Android, MuMu, FlowbaseAndroid/2]
match_when: [维护 mobile/android 渲染引擎与桥接]
created_at: 2026-12-26 22
updated_at: 2026-12-26 23
last_verified_at: 2026-12-26 23
decision_policy: verify_before_decision
scope: [mobile/android, mobile/README.md]
---

为避免系统 WebView 版本差异，用户批准 Android 宿主内置 GeckoView 162。迁移须保留现有终端识别、双桥协议和动态 React 区块。升级前从目标 AAR 的 aar-metadata.properties 核对最低编译 SDK（含次版本），不要据此提高设备最低版本。
