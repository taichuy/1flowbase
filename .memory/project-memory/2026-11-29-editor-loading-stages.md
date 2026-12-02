---
memory_type: project
topic: 编辑器按查看与编辑阶段加载
summary: 用户驳回改变既有界面的轻量 JSON 预览。恢复原 Monaco 查看器，保留核心按需加载和语言服务后台初始化。
keywords:
  - monaco
  - json-preview
  - editor-loading
match_when:
  - 修改 JSON 预览、编辑器预热或 Monaco 语言加载
  - 评估继续裁剪 Monaco 核心或调整生产静态资源缓存
created_at: 2026-11-29 00
updated_at: 2026-11-29 09
last_verified_at: 2026-11-29 09
decision_policy: verify_before_decision
scope:
  - web/app/src/shared/ui/json-preview
  - web/app/src/shared/code-block
  - web/app/src/features/frontstage/lib/jsx-studio
---

# 编辑器按查看与编辑阶段加载

用户拒绝了会改变 MCP 客户端配置中 JSON 高亮、排版和查看体验的性能优化。恢复原共享 Monaco 查看器、样式和交互。JSON 预览打开时仍加载核心与 JSON 语言，TS/JS 语言服务继续按需加载，补全和诊断不阻塞输入。此次修正已在开发环境验证，没有单独截止日期。

以后尝试替换查看器时，第一验收项是既有外观和交互一致性，应在用户实际指出的 MCP 配置弹窗取证，并与其他共享入口核对。旧有“查看路径零 Monaco 请求”仅对应已回退的实现。
