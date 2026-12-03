---
name: frontend-development
description: 实现或审查 1flowbase web/ 页面、交互、UI 排布、schema UI、样式与接口消费。按 DESIGN.md、codebase-map 与当前源码定位资产并完成交付前实渲染截图审稿；需求决策用 problem-framing，正式验收用 qa-evaluation。
---

# Frontend Development

## Outcome and Entry

把已确认的用户流程落到现有前端结构，保证页面结构清晰、交互与文字分层得当，并保留设计与业务真值。进入 `web/` 先读 [web/AGENTS.md](../../../web/AGENTS.md) 及改动目录的局部规则；复用已确认目标、授权和 AC，不重复对齐或另开 issue。

行为验证使用 `test-driven-development` 的风险策略；缺失业务语义或扩大目标、权限、contract 时回到 `problem-framing`，局部实现选择继续执行。

## Non-Negotiable UI Craft Redlines

涉及页面或组件实现时，写代码前直接执行以下 6 条红线（细则与槽位模板见 [visual-baseline](references/visual-baseline.md)）：

1. **交互与文字分槽，拒绝怼行**：页头、区块头、工具栏、表格行与表单项中，标题 / 简短说明 / 状态事实 / 操作动作必须分槽排布；补充说明下沉到次级行、字段 `extra`、Tooltip 或 Drawer，禁止把长文案、多个 Tag 和多组按钮挤在同一行。
2. **单一主 CTA，消灭按钮墙与卡片墙**：同一操作区最多 1 个主 CTA；模式切换、筛选条件、视图切换优先用 `Segmented / Tabs / Select / Switch / Radio`，禁止并排带框按钮墙；禁止 `Card` 套 `Card`，用留白、`1px` 结构线和表面层差分组。
3. **零装饰噪音**：区块直接以标题开头，禁加眉标（eyebrow/kicker）、无顺序意义的装饰编号（`01/02`）、假 `LIVE` 红点及无交互装饰性胶囊/边框 Tag；状态色只表达系统事实。
4. **首屏与排版纪律**：控制台/管理页零营销头图，首屏直接进入任务内容；正文区收敛为 3 档字号（密集表格/监控台最多 4 档），用字重与中性色阶拉主次；数值/计数/时间列加 `tabular-nums`，说明正文 `<= 65ch`。
5. **动效与样式边界**：禁 `transition: all`（须显式声明过渡属性、`140–240ms ease-out`、尊重 `prefers-reduced-motion`）；样式调整固定按 `theme token → first-party wrapper → explicit slot → stop`，禁裸写全局 `.ant-*`。
6. **先查地图再动手，可见 UI 交付前必审实渲染截图**：先读 [codebase-map](references/codebase-map.md) 复用既有 `shared/ui` 与 feature 资产；**凡涉及可见 UI 改动，交付前默认必须通过本地或远端 `page-debug` 截取桌面（首屏 + 滚动下方）与 `390×844` 移动端真图并按 [browser-verification](references/browser-verification.md) 清单自审修复**（仅纯非视觉逻辑改动可明示跳过）。

## Design Truth and Architecture

[DESIGN.md](../../../DESIGN.md) 是前端唯一设计真值；skill 提供定位、微观排布应用与视觉审稿方法，不维护第二套配色 / 圆角 / 状态色规范。精确 token 与主题值以 [tokens.css](../../../web/app/src/styles/tokens.css) 和 [theme.ts](../../../web/packages/ui/src/theme.ts) 为准，不从业务页硬编码样式反推全局规范。

```text
设计约束：DESIGN.md → theme / token → shared UI → feature 局部实现
业务真值：backend DTO → api-client → feature api → UI
结构归属：app-shell / routes → features/* → shared/*（仅真实共享）
```

- Shell 复用 Ant Design 与 `web/app/src/shared/ui/` 既有共享组件；Canvas / Inspector 使用现有 Editor UI，不另建视觉体系。
- 业务数据、权限、状态原因、排序 / 筛选 / 聚合由后端提供；前端拥有展示、交互与客户端草稿，不推断缺失业务真值。
- 接口字段沿用后端 DTO 原名；导航与按钮可见性不构成 API 授权。
- 单 feature 请求编排留在 `features/*/api`，跨 feature 真实复用才提到 `shared/api`；schema 关系为 `shared/schema-ui → feature schema → node definitions → renderer / consumer`。

## Read by Task

只读取命中任务与直接风险的行；设计与源码冲突时说明偏离，不能以同步为由修改产品语义。

| 任务信号 | 最短入口 |
| --- | --- |
| 快速定位 feature、现成 `shared/ui`、路由、样式真值 | [codebase-map](references/codebase-map.md) |
| 页面排布、防拥挤槽位、控件选型、DESIGN.md 章节与样式边界 | [visual-baseline](references/visual-baseline.md) → `DESIGN.md` 对应章节 |
| 目录落点、API 编排、上提边界、schema / node 分层 | [placement-rules](references/placement-rules.md) |
| 入口层级、L0–L3、Drawer/Inspector、同类对象行为 | [interaction-architecture-gate](references/interaction-architecture-gate.md) |
| DTO、权限消费、取消、SSE/流式状态 | [consumer-contracts](references/consumer-contracts.md) → 受影响源码 |
| i18n key / value、owner、unused key | [i18n-rules](references/i18n-rules.md) |
| 报表、ECharts、JS Block chart | [chart-reporting](references/chart-reporting.md) |
| 浏览器截图取证与交付前 8 项视觉审稿 | [browser-verification](references/browser-verification.md) |
| 新公共 props、抽象、重复防御或 UI 坏味道 | [design-rules](../_shared/design-rules.md)；坏味道查 [anti-patterns](references/anti-patterns.md) |
| 实现完成、风险自查与交付证据收敛 | [review-checklist](references/review-checklist.md)；合法例外查 [pressure-scenarios](examples/pressure-scenarios.md) |

## Execution and Handoff

- 开发顺序固定为：`查 codebase-map 与主路径 → 复用现有组件搭结构 → 按 visual-baseline 调槽位与样式 → TDD + 实渲染截图审稿（单轮集中修完）`。
- 缺后端 DTO / 聚合时联动 `backend-development`，不添加前端兼容推断。
- 测试资源沿用仓库包装器与 `.1flowbase.verify.local.json`，不写死并发；执行成本、停止与证据复用见 `test-driven-development`。
- 完成开发后使用 `qa-evaluation`；交付保留页面 / 组件 / API 消费链、截图审稿结论与证据指针，已有 AC 逐点映射，不复制代码或重述 diff。
- 当前结果与直接风险证据充分即停止；受限环境缺截图时明确标为未验证，不口头宣称视觉通过，也不自动升级全仓 lint / build / 全站回归。
