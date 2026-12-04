---
name: frontend-development
description: 实现或审查 1flowbase web/ 页面、局部样式隔离、动态主题联动、共享组件组装、数学化布局/动效/分包与接口消费。按 DESIGN.md、web/AGENTS.md 与 codebase-map 推进开发，并在交付前完成实渲染双端截图审稿；需求决策用 problem-framing，正式验收用 qa-evaluation。
---

# Frontend Development

## Outcome and Entry

把已确认的用户流程落到现有前端结构，保证任务焦点清晰、圆润柔和、交互与文字分层得当，并守住**功能完整性 > 稳定性 > 性能 > 可演进性**。进入 `web/` 先读 [web/AGENTS.md](../../../web/AGENTS.md) 及改动目录局部规则；复用已确认目标、授权和 AC，不重复对齐或另开第二套 spec 账本。

缺失业务语义或扩大目标、权限、contract 时回到 `problem-framing`；行为验证遵循 `test-driven-development`。

## 5-Step Development Pipeline

前端实现固定沿以下顺序推进，不跳步硬写样式或拍脑袋造轮子：

1. **定视觉层与页面语法**：查 [DESIGN.md](../../../DESIGN.md) 判定页面属 `Brand / Product / Tool` 哪一层，确定主任务骨架、L1 详情模型（`Drawer` vs `Inspector`）及圆润度/有框无框层级。
2. **查地图定复用与落点**：查 [codebase-map](references/codebase-map.md) 与 [placement-rules](references/placement-rules.md)，优先组合 `antd` 与 `web/app/src/shared/ui/` 既有共享原语，确定 `features/<domain>/{pages,components,api,hooks,lib,i18n}` 边界。
3. **数学定界与状态契约**：常规一维/二维静态排布直接用原生 CSS Flow / Flex / Grid 解决；一旦遇到**多分支魔数、拖拽/缩放防抖、空间碰撞、色彩对比度派生、自然物理动效、虚拟化窗口或依赖图拆包/预热**，按 [mathematical-frontend](references/mathematical-frontend.md) 与 [design-rules](../_shared/design-rules.md) 用通用数学不变量建模；接口与流式状态按 [consumer-contracts](references/consumer-contracts.md) 原字段消费。
4. **先搭组件组合，再写页面隔离样式**：先跑通功能与状态流转，再用**同目录独立块前缀 `.css` 自管页面排布与微观细节**，内部色值统一引用 `:root` 主题 CSS 变量。
5. **风险门禁与实渲染审稿**：跑受影响单测与定向门禁，可见 UI 改动通过 `page-debug` 采集桌面与 `390×844` 移动端真图并单轮修完缺陷。

## Non-Negotiable UI & Style Isolation Redlines

1. **全局动态主题 × 页面样式自管隔离**：全局样式极简且仅承载**动态主题设置**（[theme-derivation.ts](../../../web/packages/ui/src/theme-derivation.ts) + [tokens.css](../../../web/app/src/styles/tokens.css) 派生 `:root` 变量与 `ConfigProvider` token）；业务页面一律用**同目录独立前缀 `.css`**（如 `.ext-center__*`）自管样式，内部颜色/柔底/焦点必须消费 `var(--color-primary-*) / var(--bg-*) / var(--border-*) / var(--focus-ring)` 响应换肤，禁写死品牌色 hex/rgba，禁裸写全局 `.ant-*`，未经用户明确同意不改 `globals.css` / `antd-defaults.css`。
2. **三层对齐、交互文字分槽与清理残余空隙**：区分 `Page frame / Region layout / Component interior` 对齐作用域；标题、简短说明（`<= 65ch`）、状态事实与动作分槽排布，补充说明下沉 `extra / Tooltip / Drawer`；删减或隐藏内容后同步清除残留空轨道与死高度（residual gaps），保留有意图的分组留白。
3. **温润圆角与有框/无框按钮分层**：遵循温润圆角梯度（菜单项/芯片/控件 `7–8px`，图标托/气泡 `9–10px`，卡片/抽屉 `12px`，大工作区 `16–18px`）；区块唯一主 CTA 与工具栏收尾独立入口（如上传/新建）保留外框锚定边界，同排辅助工具动作（刷新/检查 `type="text"`）、底线一级导航、二级圆润轻胶囊芯片与卡片底栏次级动作用无外框消解按钮墙；管理页优先表格，仅插件/模板/组件目录使用圆润单层货架网格（参考 `extension-center`，禁 `Card` 套 `Card`）。
4. **零装饰噪音与角色化图标/文案**：区块直接以标题开头，禁眉标、无序编号 `01/02`、新注入侧边彩色竖条、假 `LIVE` 红点与无交互装饰 Tag；熟悉紧凑动作纯图标+键盘可达 Tooltip，主业务动作明确动词（可配语义图标），导航/侧栏/Tab 保留纯可见文字。
5. **可逆动效、零时长安全与单调过渡**：禁 `transition: all`，显式声明过渡属性（`140–240ms ease-out`）；瞬态浮层进出保持原点可逆，`prefers-reduced-motion` 零时长路径不得依赖动画结束事件清理焦点或滚动锁；异步路由/数据切换保持单调收敛（禁多层假骨架连续跳变）。
6. **诚实证据分级与实渲染双端审稿**：严格分离检查级别（`required | default | advisory`）与实测状态（`pass | fail | not_tested`），禁把 `not_tested` 报为 `pass`，禁为迎合 `advisory` 数值诊断去强覆写 `.ant-*`；可见 UI 改动交付前必按 [browser-verification](references/browser-verification.md) 完成桌面与 `390×844` 移动端真图审稿。

## Read by Task

| 任务信号 | 最短入口 |
| --- | --- |
| 快速定位 feature、现成 `shared/ui`、主题与路由真值 | [codebase-map](references/codebase-map.md) |
| 页面排布、双层筛选、有框/无框按钮、圆润层次与局部样式隔离 | [visual-baseline](references/visual-baseline.md) → `DESIGN.md` 对应章节 |
| 任意复杂交互/空间/动效/虚拟化/色彩/分包的通用数学建模 | [mathematical-frontend](references/mathematical-frontend.md) → [design-rules](../_shared/design-rules.md) |
| 目录落点、API 编排、上提边界、schema / node 分层 | [placement-rules](references/placement-rules.md) |
| 入口层级、L0–L3、Drawer/Inspector、同类对象行为 | [interaction-architecture-gate](references/interaction-architecture-gate.md) |
| DTO、权限消费、取消、SSE/流式状态 | [consumer-contracts](references/consumer-contracts.md) → 受影响源码 |
| i18n key / value、owner、unused key | [i18n-rules](references/i18n-rules.md) |
| 报表、ECharts、JS Block chart | [chart-reporting](references/chart-reporting.md) |
| 浏览器双端截图、无风格几何诊断与 8 项视觉审稿 | [browser-verification](references/browser-verification.md) |
| 新公共 props、抽象、重复防御或 UI 坏味道 | [design-rules](../_shared/design-rules.md)；坏味道查 [anti-patterns](references/anti-patterns.md) |
| 实现完成、门禁选择（`style-boundary` / `react-doctor` / `lazy-deps`）与交付收敛 | [review-checklist](references/review-checklist.md)；正反边界查 [pressure-scenarios](examples/pressure-scenarios.md) |

## Execution and Handoff

- 缺后端 DTO / 聚合时联动 `backend-development`，不添加前端字段别名或兼容推断。
- 测试并发遵循 `.1flowbase.verify.local.json` 与标准包装入口（`pnpm --dir web/app test`、`node scripts/node/test-frontend.js fast`），不裸跑无限制并发，不过度编写无关防御分支。
- 当前结果与直接风险证据充分即停止；受限环境缺截图时标为 `not_tested / 未验证`，完成开发后交 `qa-evaluation`。
