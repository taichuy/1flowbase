---
memory_type: project
topic: Codex 本地 Agent Logs 插件
summary: 用户批准在官方插件仓库复用原生采集器，提供本机项目自动同步和历史会话手动上传。
keywords: [agent-logs, Codex]
match_when: [后续实现或发布 Codex App 日志插件]
created_at: 2026-12-16 11
updated_at: 2026-12-16 23
last_verified_at: 2026-12-16 11
decision_policy: verify_before_decision
scope: [1flowbase-official-plugins]
---

用户授权开发本机 Codex 插件，降低 CLI 配置成本，保留原有断点和上报协议。采用同仓市场、独立分发，用户在本机选择目标服务和项目范围。未指定截止日期，开发授权不包含线上发布或上传真实记录。

2026-12-16 21 用户确认 0.6.0 多目标和分层管理方案，偏好 Codex App「更多」菜单。当前公开接口未发现菜单注册支持。仅在本机升级插件，管理界面优先 MCP Apps，支持 Codex 内置右侧面板。后续应重新核验客户端能力。

2026-12-16 22 用户批准 0.7.0 的日志服务、原生会话标题与项目历史补传，并要求直接更新本机供体验。已安装到本机，未授权代为上报真实数据。

2026-12-16 23 用户批准 0.8.0 采用接近 Codex 侧栏的项目会话树，简化常用同步交互。已更新本地安装。按本机会话文件最近修改时间排序，未开放原生菜单插槽。
