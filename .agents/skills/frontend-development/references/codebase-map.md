# Frontend Codebase Map & Shared Component Conventions

用于压缩探索路径与统一组件复用：搭页面前先查本文件选定共享原语与目标业务域；触碰动态主题底层或 `web/packages/*` 时再按需读 [theme-and-packages](theme-and-packages.md)。

## 1. Core Truth Entrypoints

| 关注点 | 精确路径 |
| --- | --- |
| 视觉设计规范真值 | `DESIGN.md`（按 [visual-baseline](visual-baseline.md) 行号局部读取） |
| 壳层与顶栏导航 | `web/app/src/app-shell/AppShellFrame.tsx`、`Navigation.tsx`、`app-shell.css` |
| 路由与权限守卫真值 | `web/app/src/routes/route-config.ts`、`route-guards.tsx`、`session-guard.tsx`、`web/app/src/app/router.tsx` |
| 应用详情 / 设置分区注册真值 | `web/app/src/features/applications/lib/application-sections.tsx`、`web/app/src/features/settings/lib/settings-sections.tsx` |
| 目录货架与局部样式隔离标杆 | `web/app/src/features/settings/components/extension-center/`（`ExtensionCenterHeader.tsx`、`ExtensionFilterSelect.tsx`、`ExtensionCard.tsx`、`extension-center.css`） |
| 跨页面客户端状态 | `web/app/src/state/`（`auth-store.ts`、`console-operation-access.ts`、`frontstage-design-mode-store.ts`、`navigation-query-scope.ts`） |
| 样式边界回归清单 | `web/app/src/style-boundary/scenario-manifest.json` |

## 2. Shared Component Selection & Composition Conventions

### 2.1 High-Frequency Reusable UI (`web/app/src/shared/ui/` & Domain Surfaces)

搭新界面或重构旧页时，命中以下场景直接复用对应共享组件，禁止在页面里重复手搓同类外壳：

| 业务与交互场景 | 必选共享原语 | 路径 |
| --- | --- | --- |
| 带二级侧栏的分区页（Settings / Application 等） | `SectionPageLayout`、`SectionSidebarNav`（设置内容面配合 `features/settings/components/SettingsSectionSurface.tsx`） | `shared/ui/section-page-layout/` |
| 管理型数据列表（筛选 + 表格 + 行动作收敛 + 移动列表） | `DataTableLayout`、`DataTable`、`DataTableRowActions`、`DataTableColumnSettings`、`DataTableMobileList` | `shared/ui/data-table/` |
| 工具栏按内容自适应宽度下拉 | `AutosizeSelect`（紧凑前缀胶囊下拉参考 `ExtensionFilterSelect`） | `shared/ui/autosize-select/` |
| 保持上下文的侧滑详情 / 编辑表单（Shell L1 模型） | `ResizableDrawer` | `shared/ui/resizable-drawer/` |
| 阻断式新建 / 复杂确认弹窗（固定高度内部滚动） | `FixedHeightModal`、`ModalWidthResize` | `shared/ui/fixed-height-modal/` |
| 可展开配置分组 / 轻量无卡片列表 | `CollapseShell`、`.structured-list` | `shared/ui/collapse-shell/`、`structured-list/` |
| 显式单一滚动容器 / 可拖动视口钳制浮动窗 | `ScrollableSurface`、`WindowWorkspaceProvider` + `WindowWorkspaceWindow` | `shared/ui/scrollable-surface/`、`window-workspace/` |
| 加载占位态 / 无权限拒绝空态 | `LoadingState`、`PermissionDeniedState` | `shared/ui/loading-state/`、`PermissionDeniedState.tsx` |
| JSON 预览 / API 文档调试 / Markdown 编辑 | `JsonPreviewBlock`、`ApiDocsExplorer`、`MarkdownIrEditor` | `shared/ui/json-preview/`、`api-docs/`、`markdown-ir-editor/` |
| 用量趋势图 / 剪贴板复制反馈 | `TokenTrendChart`、`copyText` / `useClipboardCopy` | `shared/ui/token-trend/`、`clipboard/` |

同级共享基础目录（`web/app/src/shared/`）：`api/`（多 feature 共享请求编排）、`code-block/`、`i18n/`、`schema-ui/`（通用 schema 表单基础）、`theme/`（首屏主题快照缓存）、`user-preferences/`、`utils/`（无副作用纯函数）。

### 2.2 Composition & Non-Intrusive Styling Convention

- **共享管骨架，页面管排布**：共享组件负责稳定的交互行为、可访问性与结构槽位（props / slots）；具体页面的栅格间距、双层筛选排布和局部视觉微调写在**页面同目录独立块前缀 `.css`** 中。
- **不以单页特例侵入公共层**：不要为了某一个业务页面的特殊间距或临时需求去给 `shared/ui/*` 加单页专用 `boolean` 开关或改写默认全局样式；确有两个以上 feature 出现相同稳定变体时，再按语义命名扩展公共 slot/variant（详见 [placement-rules](placement-rules.md)）。

## 3. Feature Domains (`web/app/src/features/`)

| Feature 目录 | 业务域职责 | 典型子目录 |
| --- | --- | --- |
| `auth/` | Brand Layer 登录、透视水波 Canvas 动效与空闲预热 | `pages, components/hero, api, i18n, lib` |
| `applications/` | Home 应用目录、创建/导入、应用详情分区（API/Logs/Monitoring 等） | `pages, components, api, hooks, lib, i18n` |
| `agent-flow/` | Agent Flow 画布、NodeCard、Inspector、自动排布与 schema 渲染 | `pages, components, api, hooks, schema, store, lib, i18n` |
| `flow-editor/` | 流程编辑器 authoring、共享编辑组件与状态 | `authoring, components, store, index.ts` |
| `workflow/` | 工作流页面与注册 | `pages, components, hooks, lib, i18n, register.ts` |
| `frontstage/` | 前台页面、低代码区块装配、设计模式、树拖拽投影与预览 | `pages, components, api, hooks, lib, i18n` |
| `embedded-apps/` | 嵌入式应用宿主页面 | `pages, i18n` |
| `settings/` | 系统设置各分区（模型、权限、MCP、扩展中心、主题、组织、网络中心等） | `pages, components, api, hooks, lib, network-center, i18n` |
| `notifications/` | 通知与通信中心 | `pages, components, api, hooks, lib, i18n` |
| `me/` | 个人中心与用户偏好 | `pages, components, api, lib, i18n` |
| `webmcp/` | WebMCP 客户端工具注册与桥接 | `api, components, registration-events.ts` |

## 4. Shortest Task Routes

1. **后台数据管理列表页**：`DataTableLayout` + `DataTable` + `DataTableRowActions` → 落 `features/<domain>/pages`；行详情用 `ResizableDrawer`，阻断创建用 `FixedHeightModal`。
2. **目录 / 商店货架页**：参考 `features/settings/components/extension-center/`（双层底线+轻芯片页头、无框辅助+有框主入口、圆润 `12px` 单层网格卡片 + 同目录独立前缀 `.css`）。
3. **Settings / Application 新分区**：先改 `settings-sections.tsx` 或 `application-sections.tsx` + `SectionPageLayout`（Settings 配合 `SettingsSectionSurface`），再落 `pages/`、同目录 `.css` 与 `i18n/`。
4. **触碰全局主题、`styles/*` 或 `web/packages/*`**：按需读取 [theme-and-packages](theme-and-packages.md)。
5. **维护约定**：新增或删除 `shared/ui/` 模块或顶层 `features/` 目录时顺手同步本文件；修改 `.agents/skills/` 后运行 `node scripts/node/cli/claude-skill-sync.js`。
