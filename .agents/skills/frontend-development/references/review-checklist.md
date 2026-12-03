# Frontend Review Checklist

## Scope

实现期检查已确认结果与直接风险；进入自检 / 交付时由 `qa-evaluation` 选择 [gate lane](../../qa-evaluation/references/governance/gate-lanes.md)。本清单不要求无差别运行全仓检查，也不替代需求决策或验收点结算。

## Pre-Delivery UI Craft Audit（可见 UI 改动必查）

- [ ] **槽位与防拥挤**：标题、说明文案、状态事实与操作动作分槽清晰，无长文案与多控件怼在同一行；表格行操作满足 `<= 3` 平铺 / `>= 4` 收敛“更多”规则。
- [ ] **控件与零噪音**：同区主 CTA `<= 1`；模式/筛选使用 `Segmented / Tabs / Select / Switch / Radio` 而非按钮墙；无眉标 kicker、装饰编号 `01/02`、假 `LIVE` 指示、无交互装饰性 Tag 或 `Card` 套 `Card`。
- [ ] **排版、文案与动效卫生**：正文 3 档字号（密集台最多 4 档），数字列 `tabular-nums`，说明 `<= 65ch`，文案直白且无调试/异常对象/原始 JSON；过渡显式列属性（禁 `transition: all`）且尊重 `prefers-reduced-motion`。
- [ ] **实渲染截图审稿**：已按 [browser-verification](browser-verification.md) 完成桌面（首屏 + 滚屏）与 `390×844` 移动端截图逐项目视审稿并单轮修完碰撞、折行与溢出（纯非视觉逻辑改动需明示跳过原因）。

## Implementation Review

- 页面是否仍符合 `DESIGN.md` 的视觉层、任务域、recipe 与 L1 模型？是否已优先复用 [codebase-map](codebase-map.md) 中的 `shared/ui` 资产？
- 请求、DTO、业务状态、客户端草稿与连接状态的 owner 是否清楚？权限和流式变更对照 [consumer-contracts](consumer-contracts.md)，不要用前端推断补后端真值。
- 是否把单 feature 编排强行提到共享层，或为拆分而增加一次性 helper / props 转发层？新增或删除 `shared/ui/` 模块或顶层 `features/` 目录时，是否同步更新了 [codebase-map](codebase-map.md)？
- 样式是否落在 `token → first-party wrapper → explicit slot`？状态色、第三方原生交互与受影响消费者是否仍符合现有规则？
- route id、path、选中态及权限消费是否一致？i18n 变更是否保留已有文案值、owner 与字段语义？
- 失败测试先区分产品回归、contract 破坏、环境问题与过期断言；不为兼容旧测试加 alias、fallback 或削弱新 contract。

## Evidence By Risk

| 本次变化 | 最小证据方向 | 不由该证据推导 |
| --- | --- | --- |
| 可见 UI 改动（页面、排布、文案密度、组件、响应式） | 桌面（首屏 + 滚动下方）与 `390×844` 移动端真截图 + 8 项视觉审稿结论；按 diff 补定向单测 | 单测绿灯等于 UI 无挤压/无碰撞；局部页面通过等于全站 UI 通过 |
| 导航、壳层、共享样式或第三方 slot | 匹配影响面的 `check-style-boundary` component / page / file 证据 + 受影响页面截图审稿 | 样式边界通过等于泛 UI 质量通过 |
| 纯非视觉逻辑（DTO、权限、状态、流式行为） | 定向 consumer test / TDD；类型风险补 tsc；可明示跳过截图审稿 | mock 或 UI 隐藏证明服务端鉴权通过 |
| i18n 资源或 key 引用 | 按 [i18n-rules](i18n-rules.md) 做 owner 内核对并引用适用 hygiene 结果 | 为消除 warning 改展示文案 |
| 仅 AGENTS / skill / DESIGN 文档 | 引用路径与格式校验、真值一致性核对、[场景反例](../examples/pressure-scenarios.md) | 产品运行态已验收 |

命中样式影响时，使用 `node scripts/node/tooling.js check-style-boundary component|page|file ...`。共享样式 / slot 的场景与 `impactFiles` 在 `web/app/src/style-boundary/scenario-manifest.json` 维护；`boundaryNodes / propertyAssertions` 只描述边界属性，失败需保留场景、selector、实际值与截图证据。

浏览器取证按 [browser-verification](browser-verification.md)，检查 `meta.json / page.png / console.ndjson` 与业务 ready signal；缺少运行态证据时限制视觉结论并显式标为未验证。warning 与 coverage 产物落到 `tmp/test-governance/`。

## Completion And Stop

- 复用适用于当前改动的证据，只在实现、fixture、预期或相关环境改变，或仍有未覆盖风险时补跑。
- 当前结果与直接风险已覆盖即停止；完整 lint / build / style-boundary / i18n hygiene / verify-repo 默认交给 beta / CI / 专门质量工作区，成本与升级边界遵循 gate lane。
- 交付说明标明已验证、未验证和残余风险；有验收点编号时逐点映射，证据不足不写通过。
- 目标、权限、业务状态、contract 或验收语义变化才回到 `problem-framing`；既定范围内的局部实现选择不重新审批。
