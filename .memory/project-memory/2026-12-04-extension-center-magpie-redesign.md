---
memory_type: project
topic: 扩展中心 Magpie 风格双模式重构与已安装插件存储收敛
summary: 扩展中心已收敛为「已安装 | 发现」双模式，整合三级插件为统一「插件」协议维度管理，并落地自动下拉滚动与 5m 目录快照缓存。
keywords:
  - extension-center
  - magpie
  - plugins
  - infinite-scroll
  - catalog-snapshot-cache
match_when:
  - 调整或扩展 /settings/extension-center 已安装插件管理、发现货架、插件协议筛选或目录缓存策略时
created_at: 2026-12-04 11
updated_at: 2026-12-04 16
last_verified_at: 2026-12-04 16
decision_policy: verify_before_decision
scope:
  - web/app/src/features/settings/pages/settings-page
  - web/app/src/features/settings/components/extension-center
  - api/crates/api/plugins-models/src/routes/plugins_and_models/plugins/extension_center
  - api/crates/api/kernel/src/catalog_sources/official_extension_catalog
---

# 扩展中心 Magpie 风格双模式重构与已安装插件存储收敛

## 标题

扩展中心双模式架构、已安装插件专职管理与自动下拉快照缓存落地

## 时间

`2026-12-04 11`

## 谁在做什么

开发者与 AI 在 `dev` 分支（本地与 `taichuy-dev:/home/taichuy/git/1flowbase` 同步）完成 `/settings/extension-center/*` 的交互与后端数据补齐重构，并重启 `7800` 端口供公网 `https://1flowbase.taichuy.cn/` 验证。

## 为什么这样做

采用用户拍板的平衡方案：
1. 顶层拆分为「已安装 | 发现」双模式，消除旧版 10 个平铺技术 Tab 的混杂感。
2. 将早期 `runtime-extensions` / `capability-plugins` / `host-extensions` 三级暴露在 UI 层收敛为统一的「插件」领域，按协议能力芯片（模型供应商、网关与网络、系统服务与工具、终端采集器）和来源筛选；保留左侧既有设置菜单不变，并在已装插件卡片增加「打开设置」与「配置供应商」快捷入口（不改动 `/settings/model-providers`）。
3. 「已安装」默认聚焦可执行插件（`category=plugins`），并提供轻量「本地资源包」（`category=resources`）二级切换清理已下载的 `agent-flow` / `mcp` / `i18n` 包。
4. 列表交互由断链游标翻页改为 `useInfiniteQuery + IntersectionObserver` 自动下拉加载（保留厂家模型计费表格对比形态），后端为官方目录源与网关目录查询引入 `5m` 快照缓存与 `?refresh=true` 强刷旁路。
5. 顶栏与二级筛选条收敛为统一双层语法：第一行采用贯穿全宽底线的「已安装 / 发现」主导航 + 单体圆角前缀搜索框 + 轻量文字辅助操作（检查更新 / 刷新目录）+ 唯一带框「上传插件」按钮（移除底部常驻横条）；第二行合并为单一无外框轻胶囊筛选条（`全部插件 · 模型供应商 · 网关与网络 · 系统服务与工具 · 终端采集器 │ 本地资源包 · 其他`），右侧「来源：」与发现插件页「协议：」标签外置并配柔和浮层下拉菜单（`ExtensionFilterSelect`），前后端同步支持 `slot_code=other` 互斥兜底划分。

## 为什么要做

早期扩展中心赶进度采用单表混排与外网游标翻页，存在已安装可执行插件与静态资源包混杂、缺乏人类可读名称/图标/协议元数据、外网拉取慢或翻页断链等交互痛点。

## 截止日期

已于 `2026-12-04 11` 在 `dev` 分支完成实现、双端同步、`7800` 重启与实渲染验收，待用户通过公网复核。

## 决策背后动机

遵循「功能完整性 > 稳定性 > 性能 > 可演进性」与奥卡姆剃刀原则：底层保留已有安装与领域导入事务不变，只在后端投影补齐 `PluginInstallationRecord` 元数据与 `5m` `ephemeral` 目录缓存，在前端以单一滚动容器与克制卡片布局提升可管理性与弱网鲁棒性。

## 关联文档

- `DESIGN.md`
- `web/AGENTS.md`
- `api/AGENTS.md`
