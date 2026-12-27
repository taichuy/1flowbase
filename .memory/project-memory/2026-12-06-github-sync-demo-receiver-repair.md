---
title: "Gateway 至 2demo GitHub 七表接收端修复"
memory_type: project
created_at: "2026-12-06 00"
updated_at: "2026-12-22 11"
decision_policy: verify_before_decision
status: active
---

2026-12-06 00 用户授权修复 Gateway `01a19542-f73a-73cc-a7cb-90c8af254bf9` 向 `1flowbase2demo.taichuy.com` 的同步，现有每 30 分钟触发照常使用。本次在同一轮完成修复和手动端到端验证。

2demo 接收工作流 `01a19542-ebd9-7209-aadf-1f8410b48472` 的导入端点为 `/api/ex/github-sync-import`。HTTP 409 曾分别由旧 Start/Code 输出声明和 PostgreSQL 23505 引起。已通过控制台 API 修复并发布接收编排，目标库 `public.gh_sync_import_bundle(jsonb,text)` 已兼容同一观测/榜单主键的业务键迁移。已登记身份和一致的项目、范围及周期用于约束重绑定，以保留目标主键及关联。

验证证据为 Gateway 手动整链运行 `01a24717-407d-7209-bcd9-db91e3f2995f`，北京时间 00:48 成功。24 批、2,745 条，回拉、合并、成功水位更新均通过。若重现故障，按运行 ID 对照源端 HTTP 节点的状态及目标端 `flow_runs.error_payload`，避免提取含完整请求的日志预览。新部署后重新核对目标端函数、应用当前发布版本及调度配置。

2026-12-06 10 二次排查确认现行方向为 Gateway→2demo 推七表，2demo→Gateway 只通过 `gh_projects_export` 回拉项目主档。两端项目主档当时各为 2,120 条，社区精选 `gh_observations.source_kind='community_selection'` 在 Gateway 为 719 条、492 个仓库，在 2demo 为 2,235 条、1,960 个仓库。按观测业务键核对，Gateway 全部记录都可在 2demo 找到，2demo 另有 1,516 条。扩展反向观测同步涉及历史回补和长期数据归属，需要用户决定范围。

2026-12-06 10 用户确认社区精选回补和持续双向同步。已发布 2demo 接收 API 的 `gh_community_export` 与 Gateway 调度图，保留 `*/30 * * * *`。新增目标库 `gh_export_community_page` 和 Gateway 库 `gh_apply_community_page`、`gh_community_pull_cursor`。按观测业务键及项目仓库键合并，缺项目主档时先补父记录，较新的观测版本优先，成功事务推进 `(updated_at,id)` 页游标。历史回补及手动整链运行成功后，两边均有 2,236 条社区精选观测、1,961 个项目。按双向集合差对账均为零。首次运行 `01a24931-8b2e-70a6-a8ae-10c358cb4ea8` 处理末页 136 条，重复运行 `01a24932-12f9-73a2-8c61-6d2854cd1d52` 回拉 0 条并成功完成。

2026-12-22 11 用户确认处理 2demo 日榜中文标题。线上已核实当天材料有中文、主档保留旧英文。2demo public.gh_sync_import_bundle 在 gh_observations 批次后按映射项目核对官方原文或仓库名，提升已整理中文标题，回补 51 条。数据服务 github-observer 已发布版本 10（01a29bd8-a0b8-751b-a396-96b812000c9e），daily 取项目中文、当天材料中文、原有回退顺序。调试节点生成 SQL 实查 12-22 为 15/15、12-21 为 13/13 中文；未验证浏览器与下一轮 Gateway 调度。未改源端或 Cron。后续先复核线上函数和发布版本。临时回滚参考 tmp/gh-titles-20261222/backup.json。
