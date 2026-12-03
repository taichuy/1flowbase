# Visual Craft, Micro-Layout & Design Routing

## 1. Authority & DESIGN.md Routing

[DESIGN.md](../../../../DESIGN.md) 是唯一视觉设计真值；本文件提供**按任务定位章节**与**页面内微观排布执行规范**，不另立平行配色、圆角或状态色体系。精确实现值查 [tokens.css](../../../../web/app/src/styles/tokens.css) 与 [theme.ts](../../../../web/packages/ui/src/theme.ts)。

| 设计与布局问题 | DESIGN.md 入口 | 实现取证 |
| --- | --- | --- |
| 属于 Brand / Product / Tool 哪一层 | §1 真值、§2 三种视觉表达层 | `theme.ts`、`app-shell`、当前 feature |
| 品牌色、交互蓝、状态色与中性色 | §3 语义颜色系统、§9 Editor UI | `tokens.css`、状态 DTO、共享组件 |
| 字号档位、`tabular-nums`、间距、圆角、动效 | §4 排版、密度、形状、高程与动效 | `tokens.css`、最近 owner `.css` |
| 页面骨架、信息分层、交互文案分离与 Recipe | §5 页面构造（含 §5.4）、§8 Recipe | 当前 route 与 section 定义 |
| 共享组件选择与 Drawer / Inspector / Modal | §5.3 详情模型、§6–§7 组件规则 | `shared/ui` 与同类对象入口 |
| 小屏降级、键盘焦点与触摸目标 | §10 响应式与可访问性 | 受影响页面桌面与移动端截图 |
| 修改 token、first-party wrapper 或第三方 slot | §11 样式实现边界 | `style-boundary/scenario-manifest.json` |

## 2. Micro-Layout Slot Blueprints（拒绝“交互文字怼在一起”）

后台页面写丑的首要原因是**把标题、长解释、状态标签和多个按钮塞进同一个容器行**。高频区域固定按以下槽位排布：

### 2.1 页头 / 区块头
```text
[ 标题 (20px/14px 600) ]                     [ 次级动作 ] [ 单一主 CTA ]
[ 可选单行简短说明 (<= 65ch, text-secondary) ]
```
- 标题与操作区左右分槽；操作区放右侧且**最多 1 个 Primary 按钮**，不把说明文字或状态提示塞到按钮旁边。
- 禁止在标题上方叠加眉标（eyebrow/kicker）、装饰编号（`01/02`）或无交互胶囊 Tag。

### 2.2 筛选区与表格工具条
```text
[ 筛选面 (DataTableLayout filter slot): 控件均匀换行, 动作归尾 ]
--------------------------------------------------------------
[ 表格标题 / 摘要计数 ]                [ 刷新 / 列设置 / 主创建 ]
[ DataTable 主区: 唯一滚动 owner, 数值列 tabular-nums ]
```
- 筛选输入留在筛选面，表格级动作留在表格标题/工具条右侧，不把搜索框、说明段落和 5 个动作按钮混排成拥挤长条。
- 表格行操作遵守 `DESIGN.md §2.2`：总操作 `<= 3` 直接平铺；`>= 4` 显示前 2 项其余进“更多”（禁止仅为 1 个剩余项套“更多”）。
- 表格单元格语义明确：名称与长简介优先独立列或清晰主/副两行；操作列设置 `white-space: nowrap` 防止按钮文字折断挤压正文。

### 2.3 表单、配置项与分组
- 按任务分组用 `Section title` + `Divider` + 间距（`16–24px`），禁止 `Card` 套 `Card` 或为每组字段套独立白卡。
- 字段补充解释放 `Form.Item` 的 `extra` 或标签旁问号 `Tooltip`；严禁把整段解释文字直接横排挤在输入框或 `Switch` 右侧。

### 2.4 Drawer / Modal 与空状态
- `ResizableDrawer` / `FixedHeightModal` 固定分为「清晰标题栏 + 独立可滚内容区 + 右对齐底部动作栏（次动作在左，主动作在右）」。
- 空状态只保留 3 要素：「简明标题 + 1 句直白原因/引导 + 最多 1 个主动作」，不写营销式宣言或塞满辅助链接。

## 3. Control Selection, Copy & Motion Hygiene

| 交互意图 | 首选控件 | 禁止替代 |
| --- | --- | --- |
| 本区块唯一主动作 | `Button type="primary"`（每区 `<= 1`） | 并排多个 Primary 按钮 |
| 破坏性操作（删除/停用） | `Button danger`（加确认） | 普通按钮冒充危险动作 |
| 2–4 项互斥模式 / 视图切换 | `Segmented` 或 `Tabs` | 一排独立带框按钮（按钮墙） |
| 多选 / 条件筛选 | `Select` / `AutosizeSelect` / `Radio` | 按钮墙或无交互 Tag 冒充筛选 |
| 布尔启用开关 | `Switch` | 两个“启用/停用”并排按钮 |
| 低权重行内/辅助跳转 | `Button type="link" / "text"` | 带重边框的次级按钮堆叠 |

- **反装饰噪音**：除交互控件与表格/运行态真实系统状态外，禁止在标题、卡片、列表项上贴装饰性胶囊/方框 Tag，禁止假 `LIVE` 红点与无意义编号。
- **直白短文案**：标题与按钮直指动作或对象，删除“无缝/赋能/极致”等空话；长提示按需收进 `Tooltip`、`extra` 或 Drawer；默认 UI 严禁出现提示词、调试文本、异常对象或原始 JSON。
- **字号与动效**：正文锁定 3 档字号（密集台最多 4 档），靠字重与中性色阶分层，数值用 `tabular-nums`；交互过渡显式列属性（`140–240ms ease-out`），禁 `transition: all`，尊重 `prefers-reduced-motion`；后台列表保持原生滚动。

## 4. Source Ownership & Legal Negatives

- 应用详情分区真值：`web/app/src/features/applications/lib/application-sections.tsx`；设置分区真值：`web/app/src/features/settings/lib/settings-sections.tsx`。改分区先核对定义及消费者，不复制侧栏、路由或权限真值。
- 外部样本（如其他开源设计系统）只借鉴具体技法，不覆盖 `DESIGN.md` 的翡翠绿/薄荷白/操作蓝语义体系。
- **合法反例**：
  - Brand Layer 登录页允许柔光与玻璃感，不等同于后台页违禁装饰；
  - `DESIGN.md` 允许的 Surface / Page surface 圆角（`12px` / `16–18px`）不算违规；
  - 创建 / 确认类阻断任务可使用 `FixedHeightModal`，不误判为新增第三种常规详情模型。
- 源码符合边界不等于页面视觉合格；可见 UI 改动必须按 [browser-verification](browser-verification.md) 做实渲染截图审稿。
