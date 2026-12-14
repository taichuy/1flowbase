---
memory_type: feedback
feedback_category: interaction
topic: 新手引导交互形态
summary: 新手引导必须采用全屏聚光灯镂空遮罩 + 目标元素锚点跟随气泡 + 真实可交互点击，不要做成固定角落的静态引导卡片。
keywords:
  - onboarding
  - 新手引导
  - spotlight
  - 聚光灯
  - driver.js
match_when:
  - 设计或实现新手引导、功能导览、交互式向导等引导类前端能力
created_at: 2026-12-02 22
updated_at: 2026-12-02 22
last_verified_at: 2026-12-02 22
decision_policy: direct_reference
scope:
  - web/app/src/app-shell/shell-surfaces
  - runtime-extensions
---

# 新手引导交互形态

## 标题

新手引导采用全屏聚光灯镂空遮罩与锚点跟随气泡

## 时间

`2026-12-02 22`

## 规则

1. 新手引导必须提供全屏暗色遮罩与目标元素精准镂空高亮框（四向面板围合，保留目标区域真实可点击）。
2. 引导说明卡片必须锚点跟随目标元素并带方向指示箭头，而非固定停靠在页面角落的静态卡片。
3. 支持直接点击高亮目标元素联动推进、键盘方向键 / Enter / ESC 快捷操作，以及完成后和选择「下次不再弹出」时的严格防重复弹出边界。

## 原因

固定右下角的静态卡片脱离目标元素上下文且缺少真实交互牵引，用户无法直观定位界面入口与实际操作位置；参考 Sub2API / driver.js 形态更能有效引导首配。

## 适用场景

所有面向管理员或普通用户的页面导览、新手引导插件以及全局 Shell Surface 引导协议设计。

## 备注

2026-12-02 管理员新手引导迭代中由用户提供 Sub2API 截图明确指出。
