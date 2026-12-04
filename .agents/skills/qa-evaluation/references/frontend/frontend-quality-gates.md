# Frontend Quality Gates

## Single Source Of Truth

前端视觉、布局、圆角、控件权重与工程隔离规则以 [DESIGN.md](../../../../../DESIGN.md)、[web/AGENTS.md](../../../../../web/AGENTS.md) 及 `frontend-development` 为唯一真值。本文件只定义 **QA 独立验收门禁、运行态取证标准与严重度判定**，不维护平行视觉规范。

## Gate 1: Visual Quality & Dual-Viewport Reality

- 可见 UI 变更必须以真实渲染证据结算，拒绝“代码编译过即视觉通过”。
- 受保护路由统一使用 `page-debug` 自动会话取证（禁临时脚本直调 `/api/public/auth/sign-in`），按影响面抓取桌面（`1440×900`）与移动触控（`--viewport 390x844t`）快照，记录请求路径、最终 URL（含重定向 `--wait-for-url`）及 `outputDir` 下的 `page.png`、`meta.json`、`console.ndjson`。
- 对照 `DESIGN.md` 核查：标题/说明/状态/动作是否分槽零残余空隙、温润圆角梯度是否自然、主动作有框 vs 同排辅助动作/二级轻芯片无框分层是否清晰、刷新状态是否未滥用整区 `Spin` 遮罩、空元数据是否已省略而非堆砌 `—`。
- **物理几何诊断边界**：查看 `meta.json` 的 `advisoryDiagnostics`（横向溢出、极小字号、遮挡控件、紧凑触控目标）。真实溢出与遮挡属缺陷；对第三方组件库固有微指标保持 `advisory`，**严禁开发者为清空提示强写裸 `.ant-*` 样式覆写**。

## Gate 2: Global Dynamic Theme × Page-Isolated CSS Boundary

核查样式落点是否严格守住以下四级边界：

| 层级 | QA 裁决 | 核验要点 |
| --- | --- | --- |
| `Global Theme Vars` | 允许（受控） | 全局样式仅承载动态主题派生（`tokens.css` + `theme-derivation.ts` 对称维护 `:root` 变量與 `ConfigProvider` token） |
| `Page Co-located CSS` | 默认推荐 | 页面使用同目录独立块前缀 `.css` 自管布局，并通过 `var(--*)` 消费动态主题（禁写死 `#00ab73` 等静态品牌色导致切主题破相） |
| `Explicit Slot Override` | 谨慎受审 | 必须从自有前缀容器出发命中单一明确 slot；若改动 `display/position/height/padding/gap/overflow` 等布局属性，必须附 blast radius 说明并跑 `check-style-boundary` |
| `Bare / Recursive Third-Party Override` | **阻断（`High`）** | 裸写 `.ant-*`、跨多层第三方内部 DOM 链或用 `transition: all` 污染组件交互 |

- 仅当触碰共享壳层、全局样式或第三方组件 slot 覆写时，才运行 `node scripts/node/tooling.js check-style-boundary component|page|file ...`（页面纯自有局部 `.css` 无需空跑该门禁）。

## Gate 3: Navigation, Consumer Contract & Test Fidelity

- **导航与权限同源**：导航文案、`route id`、`path`、选中态与后端 `SettingsFeature` / 单接口 console operation 权限投影保持同源；前端隐藏入口不代表后端已鉴权。
- **测试保真度核查**：跨登录/会话测试须挂真实应用 runtime；lazy 组件与异步查询须等待真实内容就绪后再做否定断言；性能采样在 `coverage` 模式下超阈值记为 warning，不冒充未采样 `run` 模式延迟通过。
