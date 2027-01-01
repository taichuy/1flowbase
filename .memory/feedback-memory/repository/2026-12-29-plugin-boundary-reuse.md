---
memory_type: feedback
feedback_category: repository
topic: 横向插件扩展不按每个业务流程新增宿主适配
summary: 先发现和组合已有协议能力；插件身份不是底座业务分派依据，必要的强耦合按证据保留。
keywords: [plugin, extension-bus, lifecycle, hook, protocol]
match_when: [开发插件遇到底座缺口, 审查插件特例, 计划新增扩展点]
created_at: 2026-12-29 15
updated_at: 2026-12-29 15
decision_policy: direct_reference
scope: [1flowbase, runtime-extensions]
---
规则：AI 先核对既有协议和真实调用流程，优先组合现有授权能力；不能每增加一个插件或流程就给底座增加一个扩展点。必要的安全或强耦合能力可保留；真实通用缺口须先单独说明方案，不默认获准修改底座。
原因：让同类新实现能独立接入，避免底座维护厂商规则与插件业务或工作流专属参数。
适用场景：公开和商业插件的设计、宿主边界审查，优先处理开放插件。具体排除范围以当前任务授权为准。
