---
memory_type: project
topic: 角色管理页面性能边界
summary: 用户确认方向 B，左侧列表独立计时，不能以目录加速代替截图体验。
keywords: [settings, roles, performance]
match_when: [复查角色加载与切换体验]
created_at: 2026-12-28 10
updated_at: 2026-12-28 10
last_verified_at: 2026-12-28 10
decision_policy: verify_before_decision
scope: [api, web]
---
2026-12-28 10 用户批准由开发助手按方向 B 处理角色首屏和切换，原因是左侧等待、公共目录串行查询及切换重建是不同成本。目标是无额外依赖、无全角色预载、不改变接口、权限与多语言回退语义，左右分开测并保护切换中的写入对象。未指定截止日期。若需扩大到全局启动或远端部署，另行确认，不从本次授权推导。
