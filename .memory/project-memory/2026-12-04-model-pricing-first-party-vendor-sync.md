---
memory_type: project
topic: 官方模型计费目录收敛至 14 家 AI 模型发布原厂与缓存缺省补齐
summary: taichuy/1flowbase-official-plugins 的小时级模型计费同步收敛至 14 家原生大模型发布厂家及自研模型族，清理非原厂存量、保留范围内历史规则，并按计费恒等式将省略的 cache_hit/cache_write 回退为当档 input 单价。
keywords:
  - model-pricing
  - 1flowbase-official-plugins
  - first-party-vendors
  - cache-write-fallback
  - billing-catalog
match_when:
  - 调整 /settings/extension-center/model-pricing 上游模型价格采集范围、厂家白名单或缓存单价缺省策略时
created_at: 2026-12-04 13
updated_at: 2026-12-28 21
last_verified_at: 2026-12-17 12
decision_policy: verify_before_decision
scope:
  - /home/taichuy/git/1flowbase-official-plugins/scripts/model-pricing/sync.mjs
  - /home/taichuy/git/1flowbase-official-plugins/.github/workflows/model-pricing-sync.yml
  - web/app/src/features/settings/components/billing/PricingCatalogPanel.tsx
  - api/crates/control-plane/src/billing/rating.rs
---

# 官方模型计费目录收敛至 14 家 AI 模型发布原厂与缓存缺省补齐

## 标题

官方模型计费上游采集原厂白名单收敛、历史保留与自动缓存缺省单价补齐

## 时间

`2026-12-04 13`

## 谁在做什么

开发者与 AI 调整公开插件仓库 `taichuy/1flowbase-official-plugins`（`main` 分支）的 `scripts/model-pricing/sync.mjs` 与 `.github/workflows/model-pricing-sync.yml`，为 `/settings/extension-center/model-pricing` 收敛上游价格同步范围。

## 为什么这样做

采用用户确认的平衡方案：
1. **锁定 14 家主流 AI 模型原生发布厂家**：国际 6 家（`openai`、`anthropic`、`google`、`xai`、`mistral`、`cohere`）与国内 8 家（`deepseek`、`alibaba`[合并 `models.dev: alibaba` 与 `LiteLLM: dashscope`]、`zai`、`kimi`、`minimax`、`volcengine`、`tencent`、`stepfun`），不再从 `models.dev` 与 `LiteLLM` 的 448 个第三方中转网关、云托管包装或套餐变体渠道全量拉取。
2. **本家模型族前缀守卫**：对兼营第三方模型托管的云平台（`alibaba`、`volcengine`、`tencent`、`mistral`、`cohere`）只匹配各自本家自研模型前缀（如 `qwen*`/`qwq*`、`doubao*`、`hy*`/`hunyuan*`），并排除 OpenAI 的 `ft:*` 微调占位项。
3. **历史存量只留不删**：移除 `sync.mjs` 对存量非候选 `pricing.json` 文件的 `unlinkSync` 删除逻辑（`removed` 恒为空），仓库已落盘的 3,200 条历史规则保持不动，避免破坏已同步工作区的规则引用。
4. **自动缓存缺省单价回退**：在 `input` 与 `output` 有效且上游未提供非法值的前提下，对省略 `cache_write` 或 `cache_hit` 的自动缓存/无缓存模型（含分段上下文 `tiers` 与 `*_above_Nk_tokens`），按 `api/crates/control-plane/src/billing/rating.rs` 的 `ordinary_input = input - cache_hit - cache_write` 恒等式回退为当档 `input` 单价，并在 `extensions.price_sync.meters` 标记 `fallback_from: 'input'`。

## 为什么要做

此前全量拉取上游导致仓库膨胀至 143 个 `@provider` 目录、3,200 个文件（90% 以上为第三方聚合路由与云托管渠道），同时 Google、xAI、Mistral、豆包及部分 Kimi / OpenAI 模型因自动缓存不额外收写入费而在上游省略 `cache_write` 被全部跳过，无法覆盖真正的原厂新模型。

## 截止日期

于 `2026-12-04 13` 完成公开仓库 `main` 分支同步推送、GitHub Actions 验证与 `1flowbase` 消费端核验。

## 决策背后动机

遵循「功能完整性 > 稳定性 > 性能 > 可演进性」与第一性原理：只改单一数据源头即可阻断上游渠道噪音继续扩散，同时保持存量目录不可变兼容与计费数学一致性。

## 2026-12-17 11 本地消费边界

用户要求清理已下载的非原厂报价且不动在用模型与价格。开发助手依据插件仓库实际 PROVIDERS 和模型族限定核对本地开发库；上游保留历史文件不意味着消费端应全量安装。默认目录仅补缺，保留 zero/any、既有价格与引用。此授权只覆盖本次本地清理，截止 2026-12-17 11，不覆盖生产、上游历史删除或后续清理；后续重新核实数据与授权。

## 2026-12-17 12 手动同步

用户确认由开发助手在 dev 实现手动同步后台任务、有限网络重试、真实进度弹窗和取消，避免长请求超时及不透明失败。用户自行决定何时同步本地价格，不增加定时同步，不改官方仓库调度。本阶段截止 2026-12-17 12，后续操作重新核验环境和权限。

## 2026-12-28 15 同步边界

用户明确本阶段由 AI 修复原厂同步任务并实际拉取上游到本地目录，不是仅执行 Git pull。保留 14 家原厂，模型版本与价格分开验收：调用 ID 和报价都不变时也可能换代（如 deepseek-flash），不能把版本号伪造为调用名。未指定截止日期；部署状态以远程实际提交为准。

## 2026-12-28 16 发现页交互
用户确认 AI 将扩展中心发现页的厂家模型计费从翻页表格改为连续追加卡片和详情抽屉。目的为弱网下回看已加载模型并区分版本和调用 ID；不改安装后的规则管理页，无指定截止日期。

## 2026-12-28 21 远程目录分页
本轮用户明确改为清除非原厂存量，替代此前保留所有历史源文件的口径；官方仓库 296658d5 发布 14 家 443 项（不含 zero/any）。主仓无筛选按目录索引及目标页直接读取，无本地快照，筛选保留搜索路径。授权不延伸至本地已安装配置或未来删除。
