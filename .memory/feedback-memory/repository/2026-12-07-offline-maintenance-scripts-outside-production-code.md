---
memory_type: feedback
feedback_category: repository
topic: 业务未使用的离线运维与压缩脚本不得默认放进正式生产代码
summary: 线上业务运行时不调用的离线压缩、历史数据迁移或运维脚本，不得默认编入生产 crate/应用代码，应隔离到测试/非默认 feature/独立运维边界。
keywords:
  - storage_maintenance
  - offline-script
  - production-boundary
  - examples
  - feature-gate
match_when:
  - 新增或调整历史数据压缩、一次性迁移、运维修复或诊断脚本代码时
  - 需要决定工具代码放在生产 src、非默认 feature 还是测试/脚本目录时
created_at: 2026-12-07 19
updated_at: 2026-12-07 19
last_verified_at: 2026-12-07 19
decision_policy: direct_reference
scope:
  - api/crates/storage/durable/postgres
  - api/
  - scripts/
---

# 业务未使用的离线运维与压缩脚本不得默认放进正式生产代码

## 时间

`2026-12-07 19`

## 规则

1. 只要业务运行路径（`api-server` / `control-plane`）不调用，仅服务于人工触发的历史数据压缩、离线回填或运维维护逻辑，**不得默认编译进正式生产代码与默认公开 API**。
2. 真正被线上业务复用的最小共享常量/能力（如实时删除作业使用的 `RECLAIM_CONTENTS` SQL、请求结束实时封存 `seal_and_publish_client_archive`）留在正式存储层；纯离线批处理搬运器、进度回调与 CLI 入口应放进非默认 Cargo feature（如参照现有 `responses-history-migration` 做法）或测试/独立维护边界，确保生产二进制零编译、零暴露。
3. 带本机绝对路径的一次性运维 shell 脚本（如指向特定环境 `.env` 的 `compact-runtime-storage-dev.sh`）不得放进正式跟踪代码目录。

## 原因

将线上业务完全不调用的离线脚本逻辑直接放在正式 `src/` 中，会污染生产 crate 的公开 API 面与编译产物，并容易让开发者误以为后台会自动/动态执行历史压缩，增加维护与心智负担。

## 适用场景

- 历史数据离线压缩、清理、回填、校验 CLI 或运维脚本。
- 需要复用存储层编解码器但仅在人工运维或测试场景执行的工具代码。

## 备注

用户于 `2026-12-07 19` 在审查 `storage_maintenance` 与 `compact_runtime_storage` 改动位置时明确提出纠正。
