# Frontend Codebase Map

用于压缩前端探索路径：改代码前先查此图，1 跳定位既有共享组件、业务域与真值文件，避免盲搜目录和重复造轮子。

## 1. Core Truth Files

| 关注点 | 精确路径 |
| --- | --- |
| 设计规范真值 | `DESIGN.md` |
| CSS 变量 / 全局基线 / Antd 补丁 | `web/app/src/styles/tokens.css`、`globals.css`、`antd-defaults.css` |
| Ant Design 主题配置 | `web/packages/ui/src/theme.ts`、`app-theme-provider.tsx` |
| 壳层与顶栏导航 | `web/app/src/app-shell/AppShellFrame.tsx`、`Navigation.tsx`、`app-shell.css` |
| 路由与权限守卫真值 | `web/app/src/routes/route-config.ts`、`route-guards.tsx`、`session-guard.tsx` |
| 路由树入口（不再堆业务） | `web/app/src/app/router.tsx` |
| 应用详情 / 设置分区定义 | `web/app/src/features/applications/lib/application-sections.tsx`、`web/app/src/features/settings/lib/settings-sections.tsx` |
| 跨页面客户端状态 | `web/app/src/state/`（`auth-store.ts`、`console-operation-access.ts`、`frontstage-design-mode-store.ts`、`navigation-query-scope.ts`） |
| 样式边界回归清单 | `web/app/src/style-boundary/scenario-manifest.json` |

## 2. Reusable Shared UI (`web/app/src/shared/ui/`)

写新 UI 前先核对是否已有现成组件（目录级索引；具体 props 直接读对应 `.tsx`）：

| 场景 | 共享组件 / 样式 | 路径（`web/app/src/shared/ui/` 下） |
| --- | --- | --- |
| 分区侧栏页（Settings / Application 等） | `SectionPageLayout`、`SectionSidebarNav` | `section-page-layout/` |
| 列表页：筛选区 + 表格主区 | `DataTableLayout`、`DataTable`、`DataTableRowActions`、`DataTableColumnSettings`、`DataTableMobileList` | `data-table/` |
| 自适应宽度下拉选择 | `AutosizeSelect` | `autosize-select/` |
| 可拖宽侧滑详情 / 编辑抽屉 | `ResizableDrawer` | `resizable-drawer/` |
| 固定高度内部滚动弹窗 | `FixedHeightModal`、`ModalWidthResize` | `fixed-height-modal/` |
| 可折叠配置分组 | `CollapseShell` | `collapse-shell/` |
| 轻量结构列表（防卡片墙） | `.structured-list` 样式模式 | `structured-list/structured-list.css` |
| 显式滚动容器 | `ScrollableSurface` | `scrollable-surface/` |
| 浮动拖动窗口工作区 | `WindowWorkspaceProvider`、`WindowWorkspaceWindow` | `window-workspace/` |
| 统一加载态 / 无权限空态 | `LoadingState`、`PermissionDeniedState` | `loading-state/`、`PermissionDeniedState.tsx` |
| JSON 预览与编辑 | `JsonPreviewBlock` | `json-preview/` |
| API 文档与调试浏览 | `ApiDocsExplorer`、`ApiDocsOperationListPane` | `api-docs/` |
| Markdown / 富文本编辑 | `MarkdownIrEditor`、`UserPreferenceVditorEditor` | `markdown-ir-editor/` |
| 用量趋势图 | `TokenTrendChart` | `token-trend/` |
| 剪贴板复制与反馈 | `copyText`、`useClipboardCopy` | `clipboard/` |
| 共享 UI 公共词条 | `en_US.json`、`zh_Hans.json` | `i18n/` |

同级共享基础目录（`web/app/src/shared/`）：`api/`（跨 feature 编排）、`code-block/`、`i18n/`、`schema-ui/`（通用 schema 表单/渲染基础）、`user-preferences/`、`utils/`（纯函数）。

## 3. Feature Domains (`web/app/src/features/`)

| Feature 目录 | 业务域职责 | 典型子目录 |
| --- | --- | --- |
| `auth/` | Brand Layer 登录与认证入口 | `pages, components, api, i18n, lib` |
| `applications/` | Home 应用目录、创建/导入、应用详情分区（API/Logs/Monitoring 等） | `pages, components, api, hooks, lib, i18n` |
| `agent-flow/` | Agent Flow 画布、NodeCard、Inspector、schema 渲染与编排 | `pages, components, api, hooks, schema, store, lib, i18n` |
| `flow-editor/` | 流程编辑器 authoring、共享编辑组件与状态 | `authoring, components, store, index.ts` |
| `workflow/` | 工作流页面与注册 | `pages, components, hooks, lib, i18n, register.ts` |
| `frontstage/` | 前台页面、低代码区块装配、设计模式与预览 | `pages, components, api, hooks, lib, i18n` |
| `embedded-apps/` | 嵌入式应用宿主页面 | `pages, i18n` |
| `settings/` | 系统设置各分区（模型、角色权限、MCP、插件、组织、网络中心等） | `pages, components, api, hooks, lib, network-center, i18n` |
| `notifications/` | 通知与通信中心 | `pages, components, api, hooks, lib, i18n` |
| `me/` | 个人中心与用户偏好 | `pages, components, api, lib, i18n` |
| `webmcp/` | WebMCP 客户端工具注册与桥接 | `api, components, registration-events.ts` |

## 4. Workspace Packages (`web/packages/`)

- `ui/`：Ant Design 主题与 `@1flowbase/ui` 设计系统基础。
- `api-client/`：底层 HTTP/SSE client、DTO 与 transport（新增模块先按平面/feature 收纳）。
- `shared-types/`、`flow-schema/`、`embedded-contracts/`：跨包类型与协议契约。
- `page-protocol/`、`page-runtime/`、`block-renderer/`、`block-sdk/`、`antd-facade/`、`native-components/`：低代码页面协议、受控区块渲染与组件门面。
- `charts/`、`rich-text/`、`embed-sdk/`：图表宿主、富文本与嵌入 SDK。

## 5. Shortest Task Routes

1. **后台数据列表页**：`DataTableLayout` + `DataTable` + `DataTableRowActions` → 落 `features/<domain>/pages`；行详情用 `ResizableDrawer`，阻断创建用 `FixedHeightModal`。
2. **Settings / Application 新分区**：先改 `settings-sections.tsx` 或 `application-sections.tsx` + `SectionPageLayout`，再落对应 `pages/` 与 `i18n/`。
3. **接新后端接口**：`web/packages/api-client`（DTO/请求）→ `features/<domain>/api`（query/mutation）→ `hooks/` 或页面消费。
4. **调视觉与样式**：全局查 `theme.ts` / `tokens.css`；局部样式放最近 owner `.css`；触及壳层/共享样式/第三方 slot 时核对 `style-boundary/scenario-manifest.json`。
5. **维护约定**：新增或删除 `shared/ui/` 模块或顶层 `features/` 目录时，顺手同步本文件对应行。
