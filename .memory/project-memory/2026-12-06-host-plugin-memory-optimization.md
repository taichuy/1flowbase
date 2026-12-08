---
title: "API 宿主代际零滞留、OpenAPI 紧凑共享、分层退避与胶水层体积瘦身交付"
memory_type: project
created_at: "2026-12-06 05"
updated_at: "2026-12-06 05"
decision_policy: verify_before_decision
status: active
---

2026-12-06 05 用户授权离线协同 Codex（`gpt-6.2-astra` 开发 + `gpt-6.2-sol` 内存取证与独立集中 QA）完成 `1flowbase` 部署与多插件启用场景的内存优化，提交链 `31bf132a8..2be9e72e2` 已同步至远端 `/home/taichuy/git/1flowbase` 与本机 `E:/code/taichuCode/1flowbase` 的 `dev` 分支（线上 `root-guigu`、`iqlater-ali` 及远端 `7600`/`7800` 运行进程保持未动，随下次正常发版部署生效；无硬性外部截止日期）。

为什么要做：线上生产启用受管插件后出现约 `+74 MiB` 匿名堆永久阶跃，多插件开发环境出现 `94 MiB` 周期性锯齿震荡与约 `20%` 空闲 CPU，且 Release 二进制文件页基数偏高（补齐 `2026-11-27` 未归因的稳态差额）。

为什么这样做（遵循功能完整性 > 稳定性 > 性能 > 可演进性、零新增第三方依赖、不设任意容量硬上限与底座收敛复杂度原则）：
1. 7 个常驻后台 worker 改持无代际窄句柄或经 `CurrentGenerationSource` 短租最新代际，消除初始代际 `ApiState` / `ApiDocsRegistry` / `Router` 永久钉死泄漏。
2. 静态 `ApiDoc::openapi()` 收敛为紧凑 UTF-8 字节缓存（消除 ~28 MiB 常驻 `serde_json::Value` `IndexMap` AST 及双份启动峰值），跨代际共享原生 `Arc<ScopePlan>` 与单次文档操作映射，单次发布只构造一份 `console_router`。
3. 通知与通信按 `installation_id` $O(1)$ 查找替代全表 `list_installations()`，准入先判待处理队列再重建 `actor`；实时通信流水线采用 `Notify` + `IdleBackoff`，持久化表后台对账采用有界几何退避（`<= 5s`）。
4. 实测证伪默认 `O3` 下的全局 `lto = "thin"`（跨包内联反使 `.text` 增 `+3.27%`），改对 `api-server` 与 6 个 HTTP/OpenAPI 胶水包设 `opt-level = "s"`（热路径包保持 `O3`），并为 Linux `dev-up` 补齐默认 `_RJEM_MALLOC_CONF="thp:never,background_thread:true"`。

验证收据位于 `/home/taichuy/git/1flowbase/tmp/test-governance/central-qa-cycle3-20261206/`（`QA_PASS`）：克隆库 `321` 插件记录 / `18` 启用下，`.text` 降 `28.05%`（`163.97 -> 117.97 MiB`），空闲 `VmRSS` 降 `34.09%`（`360.12 -> 237.38 MiB`）、`Pss_Anon` 降 `42.58%`、`VmHWM` 降 `7.21%`，双轮插件切换后 `VmRSS` 降 `44.99%`（`480.07 -> 264.09 MiB`）、`Pss_Anon` 降 `54.16%`（`348.09 -> 159.56 MiB`），空闲 CPU 降 `89.69%`，OpenAPI 与 MCP 规范化 SHA-256 `10/10` 完全一致。
