---
memory_type: project
topic: request observer plugin
summary: 用户要求商业插件旁路采集 MCP/API 请求，用户已确认平衡方案，已明确只观察实际经过入口的外部请求及模型 MCP 调用。
decision_policy: verify_before_decision
updated_at: 2026-12-29 01
---
2026-12-28 11 用户要求在商业仓库 @taichuy 下设计请求日志插件，便于调试而不干扰正常业务。普通全量、白名单、黑名单互斥；基础 URL、类型、尽可能记录 IP，Debug 可采入参与返回。共享表格与系统配置按钮、独立纯日志表、按需与分批删除，用户后续自行安排定时任务。无指定截止日期，2026-12-28 15 用户确认按实际请求次数记录，重复调用分别计数，内部服务、SQL 与同一次请求的内部分发不额外记录。

2026-12-28 15 已按用户批准实现并合入本地 dev a048cff56、商业仓 main ae48de7，未推送。QA：临时隔离宿主 rl-host 17851 使用开发测试库和临时受信任签名安装，验证 HTTP、MCP 失败、脱敏、并发分批删除和设置页；采集恢复关闭。不是日常 7800 实例。继续前重新检查进程和插件状态；真实模型 MCP、压力测试未验证。证据 tmp/test-governance/request-logger/。临时服务停止后如需回收，核实为本次 scratch 库再从 rl-host 运行 python3 tmp/test-governance/serve.py clean。无发布授权。

2026-12-28 17 用户纠正验收实例：现有 DV 3100 → 7800 才是开发环境，不另开服务替代。request-logger 0.1.1 已通过 DV3100 上传激活，临时 17851 已停；7800 恢复原信任配置后复核 verified / active。实际页 /settings/request-logger 验证 HTTP 与 MCP 表格选择、黑白名单切换，未开启采集。证据 tmp/test-governance/rl-dv/。

2026-12-29 01 用户确认在自调抽屉的采集深度与范围之间增加互斥记录类型（全部、接口、MCP），用于只采集调试所需请求；宿主在 Debug 前过滤，再与名单取交集，保留原名单和暂停状态。无指定截止日期。
