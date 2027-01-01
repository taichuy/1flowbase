---
memory_type: feedback
feedback_category: repository
topic: 已开启多模态的网关按协议保真传图
summary: 不预判供应商视觉能力；透传上游错误，按同模型直连对照排查中间层。
keywords: [网关, DSH, 多模态, 图片, 错误透传]
match_when: [网关图片转发, 多模态能力判断]
created_at: "2026-12-31 18"
updated_at: "2026-12-31 18"
decision_policy: direct_reference
scope: [1flowbase]
---
规则：用户勾选多模态时按协议完整转交图片，真实上游拒绝则向调用方传递错误，不以预判替用户决定。对照必须区分原厂直连和经其他网关。
原因：用户明确指出上游能识别但网关未传到是我们的缺陷，不能用其他模型的成功作证。
适用场景：图片附件、工具回图的映射、验证及错误归属。
