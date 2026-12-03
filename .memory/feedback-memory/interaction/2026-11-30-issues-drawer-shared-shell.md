---
title: 编排问题列表复用共享抽屉并在内容区换行
memory_type: feedback
feedback_category: interaction
created_at: 2026-11-30 10
updated_at: 2026-11-30 10
decision_policy: direct_reference
---
- 规则：Agent Flow 与 Workflow 的问题抽屉复用共享 `ResizableDrawer`，长诊断文字在列表内换行，不用加宽或横向滚动掩盖溢出；保留点击定位。
- 原因：旧实现的单行按钮会撑出内容区；内联挂载在窄屏还会被页面导航拦截点击。共享壳默认挂载加局部换行处理通过桌面和窄屏实测。
- 适用场景：维护编排问题抽屉或验证同类可点击长文本的抽屉布局。不要求更改后端诊断内容。
