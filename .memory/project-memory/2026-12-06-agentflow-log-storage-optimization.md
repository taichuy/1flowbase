---
title: "Agent Flow 发布接口与运行日志存储数学化降维计划"
memory_type: project
created_at: "2026-12-06 10"
updated_at: "2026-12-12 13"
decision_policy: verify_before_decision
status: completed
tags: [agent-flow, storage, postgres, merkle-cas, zstd, trajectory, ttft, gin, long-running-work]
---

# Agent Flow 发布接口与运行日志存储数学化降维计划

- **谁在做什么**：Root Agent 统筹两层 Issue Tree（`#3032` + `#3033`–`#3036`）及两项运行热路径延迟治理 Single Issue（`#3037`、`#3039`），在远端 `taichuy-dev` 隔离工作树通过 `codex-commander` 指挥 `gpt-6.2-astra` 完成开发、实库压缩与独立 QA 签收，并同步远端与本地双端 `dev` 分支至 `55b9f0689307c00a0165d5d9cc66ebe5b3763a73`。
- **为什么要做**：远端 7600 观察样本库 `1flowbase_gateway` 在 99,900 次 `flow_runs` 下膨胀至 88 GB（均值 ~945 KB/次）；合入存储优化并在样本库完成 130,901 条历史轨迹目录打包后，先后暴露多轮历史预锁/冷插入竞争（`#3037`）以及 PostgreSQL `EXISTS` 半连接代价除法叠加 GIN `fastupdate=on` 待刷链表导致新对话每步全表顺序扫描 445 MB（`#3039`）。
- **为什么这样做（决策背后动机）**：用户确认采用“平衡”方向并纳入历史数据在线压缩与运行热路径去耦：
  1. **信息论存储降维（`#3032`）**：有状态多轮全表含索引实测呈严格 $\Theta(N)$（16..128 轮体积下降 82.78%–96.22%），无状态全量历史重发语义 JSON 与二进区间 MMR + 左折叠峰值脊 DAG 边呈严格 $\Theta(N)$（20 轮全表体积下降 86.53%），客户端轨迹 1-hop Zstd 字典压缩 6.21×。
  2. **奥卡姆剃刀锁解耦与读写锁同构（`#3032` + `#3037`）**：`native_message` 顶层薄包装留存行内切断内容哈希与修订触发器耦合；已物化热 CAS 母版采用 `pg_advisory_xact_lock_shared`、未物化冷哈希按全事务字典序升序采用 `pg_advisory_xact_lock`，首包前非投影操作砍除全会话历史还原并升级 `flow_runs_log_conversation` 覆盖 `(turn_id, id)`。
  3. **GIN 半连接除数陷阱消除与零待刷链表（`#3039`）**：对 5 个轨迹/快照数组 GIN 索引关闭 `fastupdate=off` 并调用 `gin_clean_pending_list` 清空积压页，将跨请求步骤与打包内容引用探针从 `EXISTS / NOT EXISTS` 改为无参聚合 `count(*)`，并对同请求已存在步骤更新短路跨请求 GIN 探针（130k 行打包规模下单步访问从 55,728 页 / 178ms–2.47s 降至 4 页 / 0.017–0.069ms）。全程未修改或中断 7600 样本进程，零新增第三方依赖。
- **截止日期**：2026-12-07 23（已完成独立 QA 签收与双端 `dev` 同步）。


## 2026-12-12 13 — 在线轻编码、离线整理（与前期样本库操作分开）

- 用户批准后，Root 与中等推理 Astra 子任务在隔离副本实现，第二轮独立 QA 后本机 dev `ba02290d4` → `d116182f8`，未推送。要求原始帧、ACK、回放、隐私、备份及插件契约不变，以避免网关高并发 CPU 争用为动机，未设上线期限。禁止以历史操作当作本轮授权；未改 gateway、未部署、未回填真实库。
- 当前实现在确认新提交连续区间时免重读，v5 流式 Zstd-1 先编码后加锁，取消请求触发的归并；启动前需按 `api/crates/storage/durable/postgres/src/orchestration_runtime_repository/storage_maintenance/README.md` 核对读者、迁移、独立 drain 定时器和积压。32 KiB 是回看距离，不是输入上限。字典去重、紧凑 Merkle、可选 Trace 冷页已验，兼容新旧备份。未激活历史转换及定时器，不更改 runtime_events 及 source_watermark。
- 证据 `tmp/test-governance/agent-flow-storage-20261212/results.md`：编码 CPU 下降约 83–85%，大批基准 RSS 上升 2.6%；相对已优化 dev，20/128 轮测试物理占用下降 2.43%/3.09%，不是线上全库节省率。外部定时任务的持续吞吐、真实网关负载与 P99 仍需上线前另行核对。
