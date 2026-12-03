---
date: 2026-11-30 18
decision_policy: verify_before_decision
---

# 系统主题套餐设置（`/settings/theme`）

用户在 2026-11-30 批准在 `1flowbase` 底座中采用平衡方案实现安装级系统主题套餐（Single Issue 范围），以替代固定翡翠绿 + 深蓝配色并支持管理员通过 `antd` `ColorPicker` 自定义与切换主题。

- **边界与契约**：全系统实例级生效（登录页与全部工作区统一）；注册核心 `SettingsFeature` `system.theme`（`/settings/theme`，5 个单接口 console operation）；PostgreSQL `system_theme_presets` 表以部分唯一索引保证至多一个自定义套餐激活，并登记到选择性备份 `selective/inventory.rs`；`GET /api/public/system-metadata` 附带只读 `active_theme` 种子投影。
- **种子与派生**：每个套餐持久化 `primary_color`、`accent_color`、`surface_tint_mode`（`auto` / `custom`）、`bg_page`、`button_style`（`soft` / `solid`）；内置只读默认主题零回归透传当前翡翠绿基线，自定义套餐在前端 `@1flowbase/ui/theme-derivation` 用纯 TypeScript HSL + WCAG 2.1 对比度计算派生 AntD `ThemeConfig` 与 `:root` CSS 变量，系统状态色保持锁定，不新增第三方依赖。本轮不做深色模式或工作区/个人级覆盖。
- **当前状态**：已在远端 `taichuy-dev` 隔离 worktree `/home/taichuy/git/git_worktree/system-theme`（分支 `feat/system-theme`，基于 `ddf559281`）由 Codex 完成前后端实现、经人工审核与视觉修复，并通过 65 项后端定向测试、前端单测、Vite 构建与登录页体积门禁、以及隔离全栈 Playwright 桌面/移动端（`390×844`）端到端截图验收；未改动主目录 `/home/taichuy/git/1flowbase` 的未提交文件与 `7600` 端口。
