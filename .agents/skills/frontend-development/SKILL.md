---
name: frontend-development
description: 实现或审查 1flowbase web/ 页面、局部样式隔离、动态主题联动、共享组件组装、数学化布局/动效/分包与接口消费。按渐进式路由读取对应 reference 与 DESIGN.md 章节，并在交付前完成实渲染双端截图审稿；需求决策用 problem-framing，正式验收用 qa-evaluation。
---

# Frontend Development

## Outcome and Entry

把已确认的用户流程落到现有前端结构，守住**功能完整性 > 稳定性 > 性能 > 可演进性**。进入 `web/` 先读 [web/AGENTS.md](../../../web/AGENTS.md) 及改动目录局部规则；复用已确认目标、授权和 AC，不重复对齐或另建 spec 账本。缺失业务语义或扩大目标、权限、contract 时回到 `problem-framing`；行为验证遵循 `test-driven-development`。

## Development Pipeline

1. **定视觉层与生成式结构推导**：按 [visual-baseline](references/visual-baseline.md) 定位 [DESIGN.md](../../../DESIGN.md) 对应章节，确定 `Brand / Product / Tool` 层级与 L1 详情模型（`Drawer` vs `Inspector`），并按**问题链分层（定性 → 主任务 → 折叠溯源）× 数据形态映射载体 × 同屏单一表达（UI DRY）**推导页面/抽屉初版结构，禁止把后端 DTO 字段直接平铺成大表。
2. **选共享组件与目录落点**：常规主界面默认复用共享表格（`DataTableLayout` + `DataTable`），仅弱网/高延迟远程发现目录采用连续滚动单层卡片并保留已加载态；抽屉优先复用共享 `ResizableDrawer`（`>= 720px`），按 [codebase-map](references/codebase-map.md) 与 [placement-rules](references/placement-rules.md) 定 `features/<domain>/*` 边界。
3. **数学定界与契约消费**：常规静态排布直接用原生 CSS Flow / Flex / Grid 与 `@container` 容器自适应折列；复杂空间、拖拽、动效、虚拟化、配色或拆包按 [mathematical-frontend](references/mathematical-frontend.md) 建通用不变量；接口按 [consumer-contracts](references/consumer-contracts.md) 原字段消费并做展示层本地化与空协议字段裁剪。
4. **先搭结构组合，再写局部隔离样式**：先跑通功能，再用同目录独立前缀 `.css` 自管布局（抽屉内采用贴边 `var(--bg-page)` 浅底托单层无阴影 `var(--bg-surface)` 白块）并 100% 消费 `:root` 主题 CSS 变量。
5. **风险门禁与实渲染审稿**：跑定向测试与适用门禁，可见 UI 改动通过 `page-debug` 完成桌面与 `390×844` 移动端真图审稿并单轮修完。

## Core Invariants

**底座能力准入双条件律**：$x \in E_{\text{invariant}} \lor k(x) \ge 2 \lor x \in \partial\mathcal{P}$。仅接纳平台安全/一致性不变量（走通用生命周期钩子），或至少两个独立插件实用且净降复杂度的能力、仅底座可达的协议边界；其余留在插件。

**开源生态平权**：官方与第三方启用包的设置页同权，签名仅透明展示；`bundled_allowlist` 同验相对路径、拒绝符号链接、SHA-256 完整性与 Root 显式批准。

1. **全局主题派生 × 页面样式隔离**：全局样式仅归属动态主题设置；页面使用同目录独立前缀 `.css` 自管布局并引用 `var(--*)` 主题变量，禁写死品牌色、禁裸写 `.ant-*`，未经同意不改全局样式或为单页特例侵入共享组件。
2. **问题链分层、同屏去重（UI DRY）与零噪音**：首屏只放对象定性与核心任务载体，低频维护元数据默认折叠或入次级 Tab；已被控件选中态、二维对比总表或图表表达的事实禁止再用顶部摘要横幅或重复卡片复述；保持温润圆角与有框/无框控件权重分层，禁按钮墙、双层内嵌白边、眉标、无序编号与假状态点。
3. **等比例反馈与容器自适应**：瞬态写操作结果走 `message` 轻消息（禁塞常驻 `<Alert>` 横幅），次级提示用无框内联弱文字，阻断确认统一用宿主主题受控 `Modal / Popconfirm`（严禁 `window.confirm / alert / prompt`）；多列模块绑定 `@container` 在窄抽屉与 `390×844` 自然折单列。
4. **可逆动效与单调过渡**：显式声明过渡属性（禁 `transition: all`），保证浮层原点可逆、`prefers-reduced-motion` 零时长安全清理及加载单调收敛。
5. **证据诚实分级**：严格区分 `required | default | advisory` 与 `pass | fail | not_tested`，禁把未测标为 `pass`，禁为清空 `advisory` 提示强覆写第三方内部 DOM。

## Read by Task

**渐进式加载原则**：只按需读取当前任务信号命中的单篇 reference；查阅 `DESIGN.md` 时按 `visual-baseline` 指向的行号范围局部读取，不预读无关专项或整篇通读长文档。

| 任务信号 | 按需读取入口 |
| --- | --- |
| 定位 feature、选型高频 `shared/ui` 共享组件与外层组合约定 | [codebase-map](references/codebase-map.md) |
| 页面微观排布、温润圆角、有框/无框按钮、双层筛选与局部样式隔离 | [visual-baseline](references/visual-baseline.md) → 按行号读 `DESIGN.md` 命中节 |
| 触碰动态主题设置、`styles/*`、`shared/theme/*` 或 `web/packages/*` 公共包 | [theme-and-packages](references/theme-and-packages.md) |
| 美学评估、局部拥挤、色调或重心变化 | [通用视觉回归](references/mathematical-frontend.md#通用视觉回归)：按风险选择对照证据；审美提示不阻断，也不指定设计解法 |
| 展开、选中、异步执行反馈 | 先查 [DESIGN §4.5](../../../DESIGN.md#45-动效与过渡)，再按 [状态投影](references/mathematical-frontend.md#状态投影) 选最小实现与反例 |
| 多分支魔数、防抖拖拽、碰撞布局、物理动效、虚拟化或分包调度的通用数学建模 | [mathematical-frontend](references/mathematical-frontend.md) → [design-rules](../_shared/design-rules.md) |
| 判断代码目录落点、请求编排层级或是否满足跨 feature 上提条件 | [placement-rules](references/placement-rules.md) |
| 导航入口、L0–L3 层级、Drawer/Inspector 选择或同类对象交互一致性 | [interaction-architecture-gate](references/interaction-architecture-gate.md) |
| 消费后端 DTO、单接口权限 catalog、显式取消或 SSE/WebSocket 流式状态 | [consumer-contracts](references/consumer-contracts.md) |
| 新增/修改多语言词条、locale 归一化或处理 `i18n-hygiene` 告警 | [i18n-rules](references/i18n-rules.md) |
| 报表、`ECharts` 宿主渲染或低代码受控图表 primitive | [chart-reporting](references/chart-reporting.md) |
| 可见 UI 双端截图取证、`advisory` 物理几何诊断与 8 项目视审稿 | [browser-verification](references/browser-verification.md) |
| 新增公共抽象、排查 UI 坏味道或交付前选择门禁脚本 | [design-rules](../_shared/design-rules.md) / [anti-patterns](references/anti-patterns.md) / [review-checklist](references/review-checklist.md)（判例查 [pressure-scenarios](examples/pressure-scenarios.md)） |

## Execution and Handoff

- 缺后端字段或聚合时联动 `backend-development`，不在前端造字段别名或兼容推断。
- 测试并发遵循 `.1flowbase.verify.local.json` 与仓库包装脚本；直接风险覆盖即停，完成开发后交 `qa-evaluation`。
