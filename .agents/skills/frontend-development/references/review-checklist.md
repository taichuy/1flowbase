# Frontend Review Checklist

## Scope

实现期检查已确认结果与直接风险；进入正式验收时由 `qa-evaluation` 选择 [gate lane](../../qa-evaluation/references/governance/gate-lanes.md)。区分 `required | default | advisory` 与 `pass | fail | not_tested`，不无差别运行全仓门禁。

## Pre-Delivery UI Craft & Style Isolation Audit（可见 UI 改动必查）

- [ ] **全局主题联动 × 页面样式隔离**：新样式是否落在同目录独立块前缀 `.css` 中？颜色/柔底/焦点是否全部使用 `var(--color-primary-*)` / `var(--bg-*)` / `var(--border-*)` 主题变量而非硬编码品牌色？是否未擅改 `globals.css` / `antd-defaults.css` 或裸写 `.ant-*`？
- [ ] **槽位分离与零残余空隙**：标题、简短说明（`<= 65ch`）、状态与操作是否分槽排布？删除或隐藏元素后是否已清理空轨道/废包裹层（residual gaps）？表格行操作是否满足 `<= 3` 平铺 / `>= 4` 收敛“更多”？
- [ ] **圆润层次与有框/无框控件搭配**：圆角是否温润一致（`7–8px` 控件/芯片、`12px` 卡片/抽屉）？同区主 CTA `<= 1`，同排辅助动作（刷新/检查）是否采用无框 `type="text"` 而收尾关键入口保留外框？是否无眉标、无序编号 `01/02`、侧边装饰彩条、假 `LIVE` 红点及表单 `Card` 套 `Card`？
- [ ] **动效可逆、单调过渡与数学边界**：过渡是否显式列属性（禁 `transition: all`）且支持 `prefers-reduced-motion` 零时长安全清理？涉及拖拽投影、浮动视口钳制或画布排布是否使用确定性数学边界而非魔数补丁？
- [ ] **实渲染双端截图审稿**：已按 [browser-verification](browser-verification.md) 完成桌面与 `390×844` 移动端真截图 + `advisoryDiagnostics` 核查，并单轮修完真实挤压、遮挡或溢出（纯非视觉逻辑改动需明示跳过原因）。

## Evidence & Gate Selection By Risk

| 本次变化 | 最小验证与门禁入口 | 不由该证据推导 |
| --- | --- | --- |
| 可见 UI 改动（页面、排布、有框/无框控件、局部 `.css`、响应式） | `page-debug snapshot` 桌面与 `--viewport 390x844t` 真图 + 8 项审稿；按 diff 跑定向单测（`node scripts/node/cli/run-frontend-vitest.js run <path>`） | 单测绿灯等于 UI 无挤压；`advisory` 数值提示自动否决已批准设计 |
| 导航、壳层、共享样式或第三方显式 slot | `node scripts/node/tooling.js check-style-boundary component\|page\|file ...` + 受影响页面双端截图 | 样式边界通过等于泛 UI 审美通过 |
| React hooks / 异步副作用 / 渲染契约敏感文件 | 定向单测 + 受影响范围 `node scripts/node/react-doctor-gate.js` 核查 | 静态语义检查代替真实交互验证 |
| 路由懒加载、重型依赖接入、`vite.config.ts` 或 `web/app/build/*` 分包 | `pnpm --dir web/app build`（内置 Tarjan 无环 DAG 与 `SIGN_IN_BUDGET` 校验）+ `node scripts/node/vite-lazy-deps-gate/cli.js`（必要时跑 `production-bundle-profile`） | 开发态 `vite dev` 可打开等于生产无循环绑定崩溃 |
| 纯非视觉逻辑（DTO、权限、状态、流式行为） | 定向 consumer test / TDD；类型风险补 `pnpm --dir web/app exec tsc -p tsconfig.json --noEmit` | mock 或 UI 隐藏证明服务端鉴权通过 |
| i18n 资源或 key 引用 | 按 [i18n-rules](i18n-rules.md) 核对同 owner 中英文 key，引用或运行 `node scripts/node/tooling.js i18n-hygiene` | 为消除 warning 擅改用户可见文案 |
| 仅 AGENTS / skill / DESIGN 文档 | 引用路径与格式核对、`node scripts/node/cli/claude-skill-sync.js` 同步校验、[pressure-scenarios](../examples/pressure-scenarios.md) 检查 | 产品运行态已验收 |

## Completion And Stop

- 复用适用于当前改动的有效证据，只在代码、fixture 或环境变化时补跑。
- 当前目标与直接风险覆盖即停止；报告明确区分 `pass`、`fail`、`not_tested` 与 `intentional choice`。
