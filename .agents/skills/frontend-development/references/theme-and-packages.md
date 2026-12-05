# Global Theme Pipeline & Workspace Packages Conventions

## Scope & Progressive Trigger

仅当任务触及**系统动态主题设置、`web/app/src/styles/*`、`web/app/src/shared/theme/*` 或 `web/packages/*` 跨包公共模块**时按需读取本文件；日常在 `web/app/src/features/*` 开发普通业务页面无需加载。

---

## 1. Dynamic Theme Pipeline & Global Stylesheet Boundary

全站唯一合法的全局动态样式通道是**系统主题设置**，数据流固定为：

```text
SystemThemeSeed (primary_color, accent_color, surface_tint_mode, bg_page, button_style: 'soft' | 'solid')
  → @1flowbase/ui/theme-derivation.ts (HSL 空间变换 + WCAG 相对亮度对比度求解 readableOn >= 4.5)
    ├─ 注入 Antd ConfigProvider (web/packages/ui/src/app-theme-provider.tsx, 基于 theme.ts)
    ├─ 写入 document.documentElement (:root CSS custom properties)
    └─ 同步首屏快照缓存 (web/app/src/shared/theme/{theme-cache,publish-theme-snapshot}.ts)
```

### Global CSS Ownership (`web/app/src/styles/`)
- `tokens.css`：声明默认翡翠绿基准下的全套 `:root` 语义变量（`--color-primary-*`、`--color-accent-*`、`--bg-*`、`--text-*`、`--border-*`、`--status-*`、`--focus-ring`）。**新增全站语义颜色变量时，必须在 `tokens.css` 与 `theme-derivation.ts` 中成对声明**，确保默认主题与用户自定义种子主题同步生效。
- `globals.css` / `antd-defaults.css`：仅保留页面环境背景、极简盒模型/滚动条基线与经批准的主题级 Antd 默认白名单；未经用户明确同意，不为单个业务页面的布局调整扩写这两个文件。

---

## 2. Workspace Packages Conventions (`web/packages/*`)

普通页面逻辑留在 `web/app/src/features/*`；只有跨宿主独立复用、发布 SDK 或隔离协议运行时才进入 `web/packages/*`：

| 包分类与名称 | 公共职责与边界约定 |
| --- | --- |
| **设计系统基础**：`@1flowbase/ui` (`packages/ui`) | 承载 `theme.ts`、`theme-derivation.ts`、`AppThemeProvider`、`ThinkingSpin` 等全站设计系统原语；不耦合具体业务 feature 名词、路由或 `app-shell` 专属导航。 |
| **底层接口客户端**：`@1flowbase/api-client` (`packages/api-client`) | 承载原始 HTTP/SSE/WebSocket 请求 client、transport 与 DTO；新增模块按平面或资源域子目录收纳（不继续平铺根层），**DTO 字段名严格保持后端原名**，不放 React Query 缓存或 UI 展示层别名。 |
| **纯契约与 Schema**：`@1flowbase/shared-types`、`@1flowbase/flow-schema`、`@1flowbase/embedded-contracts` | 跨包共享的纯 TypeScript 类型、流程编排文档结构与嵌入协议契约；保持零业务组件与零重型运行时依赖。 |
| **低代码协议与受控宿主**：`@1flowbase/page-protocol`、`@1flowbase/page-runtime`、`@1flowbase/block-renderer`、`@1flowbase/block-sdk`、`@1flowbase/native-components` | 定义前台低代码区块协议、受控 React/Antd 组件门面与沙箱/可信渲染器；向用户区块代码暴露受控 props/primitive，不直接泄漏未受控宿主内部实例。 |
| **专项能力 SDK**：`@1flowbase/charts`、`@1flowbase/rich-text`、`@1flowbase/embed-sdk` | 图表生命周期与 `ECharts` 宿主封装（注意保持 `charts/lifecycle` 轻量，避免重型 `echarts` 本体反向打入 `shell-core`）、富文本编辑器封装与外部站点嵌入 SDK。 |

---

## 3. Verification When Modifying Theme or Shared Packages

- 修改 `styles/*`、`packages/ui` 主题派生或受监控共享样式时，运行匹配影响面的 `node scripts/node/tooling.js check-style-boundary component|page|file ...`，并在自定义主题（含 `soft` 与 `solid` 按钮模式）下核对可读性。
- 修改 `packages/*` 公共导出、跨包依赖边或 `vite.config.ts` / `web/app/build/*` 时，运行对应包单测与 `pnpm --dir web/app build`，确认类型检查、首屏预算 `SIGN_IN_BUDGET` 与 Tarjan 生产静态 chunk 无环门禁（`Cyclic SCCs = 0`）全部通过。
