# Visual Craft, Micro-Layout, Style Isolation & Design Routing

## 1. Authority & DESIGN.md Routing

[DESIGN.md](../../../../DESIGN.md) 是唯一视觉设计真值；本文件提供**按任务定位章节**、**页面样式自管隔离规范**与**微观排布蓝图**，不维护第二套配色或圆角体系。精确值查 [tokens.css](../../../../web/app/src/styles/tokens.css)、[theme-derivation.ts](../../../../web/packages/ui/src/theme-derivation.ts) 与 [theme.ts](../../../../web/packages/ui/src/theme.ts)。

| 设计与布局问题 | DESIGN.md 入口 | 实现取证 |
| --- | --- | --- |
| 属于 Brand / Product / Tool 哪一层 | §1 真值、§2 三种视觉表达层 | `theme-derivation.ts`、`app-shell`、当前 feature |
| 品牌色、交互蓝、状态色与动态主题派生 | §3 语义颜色系统、§9 Editor UI | `tokens.css`、`theme-derivation.ts`、状态 DTO |
| 字号档位、`tabular-nums`、温润圆角、可逆动效 | §4 排版、密度、圆角层级（§4.3）与动效（§4.5） | `tokens.css`、同目录局部 `.css` |
| 页面骨架、双层筛选、有框/无框按钮与货架 Recipe | §5 页面构造（含 §5.4）、§8 Recipe | `extension-center`、当前 route 与 section |
| 共享组件选择与 Drawer / Inspector / Modal | §5.3 详情模型、§6–§7 组件规则 | `shared/ui` 与同类对象入口 |
| 小屏降级、键盘焦点与触摸目标 | §10 响应式与可访问性 | 受影响页面桌面与 `390×844` 移动端截图 |
| 全局动态主题联动 vs 页面局部样式自管隔离 | §11 主题联动与页面样式隔离边界 | 局部 `.css` 前缀命名与 `style-boundary` |

## 2. Dynamic Theme × Page-Isolated CSS（防跨页破坏核心法则）

1. **全局只留给动态主题设置**：全局颜色、主按钮 `soft / solid` 风格与页面环境底色统一由 `theme-derivation.ts` 派生到 `:root` CSS 变量与 `ConfigProvider`；未经用户明确同意，业务开发禁止修改 `globals.css`、`antd-defaults.css` 或为单页布局特例污染 `shared/ui`。
2. **页面自己管自己样式**：在复用 `antd` 与 `shared/ui` 结构原语的基础上，页面的栅格、槽位间距与局部控件细节写在**同目录 co-located `.css`** 中，并使用**页面专属块前缀**（如 `.ext-center__*`、`.ext-card__*`）完全隔离选择器作用域。
3. **局部样式必须消费主题变量**：局部 `.css` 严禁硬编码 `#00ab73`、`#e6f7f2` 等品牌色，一律使用 `var(--color-primary)`、`var(--color-primary-soft)`、`var(--color-primary-text)`、`var(--bg-surface)`、`var(--bg-elevated)`、`var(--border-subtle)`、`var(--focus-ring)`，保证系统切换任意主题种子色与按钮风格时全站自然同步。
4. **三层对齐作用域与清理残余空隙**：
   - `Page frame`（页框外边距与顶层共享基线）→ `Region layout`（按内容关系选普通流/Flex/Grid，不强套 12 列栅格）→ `Component interior`（组件内边距、图标文字基线与同心圆角 $r_{\text{inner}} = \max(0, r_{\text{outer}} - d)$）。
   - 删除或条件隐藏某个区块/副标题后，必须同步移除残留的空轨道、空包裹容器或死 `min-height`（residual gaps），同时保留分组之间有意图的呼吸留白。

## 3. Micro-Layout Slot Blueprints

### 3.1 Page & Section Headers
```text
[ 标题 (20px/15px 600) ]                     [ 无框辅助动作 ] [ 唯一有框主 CTA ]
[ 可选单行简短说明 (<= 65ch, text-secondary) ]
```
- 标题与操作左右分槽；操作区最多 1 个带焦点权重的主按钮，说明文案下沉次级行、`extra`、`Tooltip` 或 `Drawer`。

### 3.2 Two-Tier Filter Header & Catalog Shelf (`settings/components/extension-center`)
```text
[ 一级底线导航: 已安装 | 发现 ]          [ 前缀搜索框 ] [ 无框刷新/检查 ] [ 带框独立入口(上传) ]
-------------------------------------------------------------------------------------------
[ 二级圆润轻芯片(8px): 全部 | 插件 | 模板 ... ]            [ 前缀紧凑下拉 ] [ 跨模块文字跳转 ]
[ 单一滚动视口: repeat(auto-fill, minmax(300px, 1fr)) 圆润 12px 单层卡片网格 ]
```
- 区分**目录/市场发现场景的圆润单层货架卡片**（卡片内分 `head 身份+主控件 / 2行简介 / foot 状态+轻量文字链接`，禁套子卡）与**后台管理表单/数据列表**（优先纵向分组与 `DataTableLayout` + `DataTable`，禁把表单字段拆成卡片墙）。
- **目录卡片与二级筛选实战防呆**：
  - **卡片空元数据直接省略，禁印孤立 `—`**：表格单元格可用 `—` 对齐空列，但目录卡片内当副标题、分类或标签为空时应直接省略或回退有效标识符，禁止在每张卡片标题下方渲染一行孤立的 `—` 占位符。
  - **二级筛选下拉紧凑自适应**：二级栏存在多个维度筛选时，优先采用紧凑前缀触发器（参考 `ExtensionFilterSelect` `28px` 轻胶囊）或 `AutosizeSelect`，避免并排堆放 4 个以上定宽标准边框 `Select`。
  - **后台静默刷新不遮罩已有内容**：已有列表或卡片数据时的后台 `isFetching` 只驱动刷新按钮 `loading` 旋转，禁止对整个内容区套 `Spin` 半透明遮罩造成画面发灰重影（仅首次无数据 `isLoading` 展示 `LoadingState`）。
- 表格行操作遵守 `DESIGN.md §2.2`：总操作 `<= 3` 直接平铺；`>= 4` 显示前 2 项其余进“更多”（禁为单个剩余项套“更多”），操作列 `white-space: nowrap`。

### 3.3 Bordered vs Borderless Controls, Contextual Icons & Motion Hygiene

| 交互角色 | 推荐形态（温润圆角基调） | 禁止写法 |
| --- | --- | --- |
| 区块唯一主动作 | `Button type="primary"`（随主题呈现柔框浅底或实心，`8px` 圆角） | 同区并排多个 Primary 按钮 |
| 工具栏收尾独立业务入口 | 默认带框 `Button`（配明确语义图标+动词，如“上传插件”） | 与三四个辅助按钮全部带框排成按钮墙 |
| 同排辅助工具动作（刷新/检查） | 无外框 `Button type="text"`（图标+简短动词） | 重边框按钮抢夺主入口注意力 |
| 二级分类/维度筛选 | 圆润无框轻芯片（`8px`，激活态 `var(--color-primary-soft)`）+ 紧凑前缀下拉 | 上下叠放双灰底 `Segmented` 或双底线 `Tabs` |
| 紧凑熟悉动作（关闭/清除） | 纯图标控件 + 键盘焦点可达 `Tooltip` + `aria-label` | 无提示的神秘纯图标按钮 |
| 导航 / 侧栏 / Tab / 下拉项 | 清晰可见文字标签（无需强塞装饰图标） | 把导航文字藏进纯图标或误判为按钮墙 |

- **反装饰噪音**：禁眉标 kicker、无序编号 `01/02`、新塞侧边彩色竖条（accent stripes）、假 `LIVE` 红点及无交互胶囊 Tag。
- **可逆动效与零时长清理**：显式列过渡属性（`140–240ms ease-out`，禁 `transition: all`）；Drawer/Popover 收起沿打开原点平滑折返；`prefers-reduced-motion` 零时长路径必须同步完成焦点恢复与滚动锁释放，不等待动画回调。
