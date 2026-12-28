---
memory_type: feedback
feedback_category: repository
topic: 登录过期提示
summary: 登录过期应使用顶部短消息，不能占登录面板布局。
keywords: [登录过期, SignInPage, toast]
match_when: [修改登录失效反馈]
created_at: 2026-12-28 17
updated_at: 2026-12-28 17
last_verified_at: 2026-12-28 17
decision_policy: direct_reference
---
规则：登录过期只在页面顶部短暂提示，超时或用户交互后消失。
原因：常驻横幅干扰登录入口的视觉层级与布局。
适用场景：已登录会话失效返回登录页，不泛化到表单错误或邀请提示。
