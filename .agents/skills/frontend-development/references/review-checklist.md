# Frontend Review Checklist

## Scope

实现期检查已确认结果与直接风险；进入正式验收时由 `qa-evaluation` 选择 [gate lane](../../qa-evaluation/references/governance/gate-lanes.md)。区分 `required | default | advisory` 与 `pass | fail | not_tested`，不无差别运行全仓门禁。

## Pre-Delivery UI Craft & Style Isolation Audit

- [ ] **全局主题联动 × 页面样式隔离**：新样式是否落在同目录独立块前缀 `.css` 中？颜色/柔底/焦点是否全部使用 `var(--color-primary-*)` / `var(--bg-*)` / `var(--border-*)` 主题变量而非硬编码品牌色？是否未擅改 `globals.css` / `antd-defaults.css` 或裸写 `.ant-*`？
- [ ] **问题链分层与同屏去重（UI DRY）**：是否按用户决策顺序分层（定性 → 主任务 → 低频溯源折叠/次级 Tab）而非直接平铺 DTO 字段？是否已裁剪无关协议空字段并格式化原始 ISO 时间？同一事实/基础价格/当前策略是否未在同屏被顶部横幅或独立卡片重复展示？
- [ ] **槽位分离、等比反馈与零残余空隙**：标题、简短说明（`<= 65ch`）、状态与操作是否分槽排布？写操作完成是否走 `message` 轻消息而非塞常驻 `<Alert>` 横幅？阻断确认是否使用宿主主题受控 `Modal / Popconfirm`（零 `window.confirm / alert`）？删除或隐藏元素后是否已清理空轨道/废包裹层（residual gaps）？
- [ ] **圆润层次、一层图底分组与容器自适应**：圆角是否温润一致（`7–8px` 控件/芯片、`12px` 模块/抽屉）？抽屉是否复用共享 `ResizableDrawer`（`>= 720px`）并以贴边 `var(--bg-page)` 浅底托起单层无阴影纯白模块（无沙箱外圈双层白边）？内部多列是否绑定 `@container` 在窄抽屉与 `390×844` 真实折为单列？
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
