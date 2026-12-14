---
memory_type: project
topic: React Doctor 局部 AST 锚定升级与 beta 门禁欠账集中闭环
summary: 已在 dev (aebdfb1bc) 将 React Doctor 审查锁从整文件 SHA-256 升级为局部目标 AST + 测试块依赖切片见证指纹并修复 CI llvm-cov 热缓存误清，随后合入 beta (2a815b179) 完成 311→0 Doctor 清零、业务瘦身与线上 verify + quality-gate (scope=ci) 全绿验收。
keywords:
  - react-doctor-gate
  - quality-gate
  - ast-anchor
  - coverage-cache
  - beta
match_when:
  - 评估 beta 发布候选 2a815b179 的门禁全绿状态或回合并回 dev
  - 维护 scripts/node/react-doctor-gate/anchors 或 quality-gate.yml 覆盖率分片/缓存配置
created_at: 2026-12-03 13
updated_at: 2026-12-03 13
last_verified_at: 2026-12-03 13
decision_policy: verify_before_decision
scope:
  - scripts/node/react-doctor-gate
  - scripts/node/verify
  - scripts/node/coverage-shadow
  - .github/workflows/quality-gate.yml
  - .github/workflows/verify.yml
---

# React Doctor 局部 AST 锚定升级与 `beta` 门禁欠账集中闭环

## 时间

`2026-12-03 13`

## 谁在做什么

通过 `codex-commander` 采取双阶段协同：先由 `gpt-6.2-astra` 在远端 `/home/taichuy/git/1flowbase`（`dev`）提交 `aebdfb1bc` 完成门禁底座去耦与缓存修复，再由 `gpt-6.2-sol` 在 `/home/taichuy/git/1flowbase_latest`（`beta` worktree）按原集中治理提示词完成 `dev -> beta` 合入、全仓存量清债、业务瘦身、运行态取证、独立复查与线上门禁收口（最终冻结候选 `2a815b1792e8dd77101bb390016053099a42a750`）。

## 为什么这样做

遵循“功能完整性 > 缺陷检出保留 > 稳定性 > 性能 > 可演进性”与零新增第三方依赖原则：
- 在 `scripts/node/react-doctor-gate/anchors/` 基于 `typescript-eslint` AST 将整文件 SHA-256 审查锁升级为局部目标构造指纹（`targets`）与单测块依赖切片指纹（`witnesses`），并在 `diff` 模式下仅阻断触及目标，消除修改无关函数或向共享测试文件追加用例引发的 74% 级联伪欠账，同时对目标或见证块的实质改动保持 fail-closed。
- 修复 `scripts/node/verify/coverage.js` 与 `.github/workflows/quality-gate.yml` 中 `cargo llvm-cov` 缓存路径与热缓存清理策略（兼容热缓存仅清 `.profraw`，不清空依赖编译产物）；`storage-postgres` 的 nextest 归档合并因缺少 `.fingerprint` 暂在 `beta`（`47420afa4`）保留原 65% 单体覆盖率阻断以确保检出口径等价（注：`dev` 上的 `aebdfb1bc` 尚未回流 `beta` 的 `47420afa4` 及后续业务修复，后续若在 `dev` 触发 `scope=ci` 需先同步或补传 `--binary-path`）。

## 为什么要做

此前共享 `beta` 分支因整文件 SHA-256 级联失效、移动靶合并冲突与 CI 冷编译，导致连续三轮自主门禁会话耗时超 15 小时仍未收口；需要从机制上解除正常迭代与静态审查锁的无效耦合，并在固定候选上一次性打通全绿发布基线。

## 截止日期

`beta` 候选 `2a815b1792e8dd77101bb390016053099a42a750` 已于 `2026-12-03 13` 通过线上 `verify`（Run `47038678012`）与完整 `quality-gate` `scope=ci`（Run `47038679657`，36 个 job 成功、0 失败）。

## 决策背后动机

在不引入第三方依赖、不牺牲缺陷检出率（30 样本检出保留率 28/28 = 100%）且不触碰远端 `7600` 端口样本的前提下，让日常修改脱离全文件哈希返工泥潭，并使 `beta` 候选具备完整可核验的本地与线上全绿收据。
