# Frontend Browser Verification, Advisory Diagnostics & Visual Critique

## Default Toolchain

- 前端页面的浏览器打开、检查、截图和交互复现，默认使用 `Playwright`。
- 受保护路由需要自动登录、等待稳定态、指定视口并导出截图 / 控制台 / `meta.json` 证据时，默认使用 `node scripts/node/page-debug/cli.js`（支持 `--viewport 1440x900`、`--viewport 390x844`、`--wait-for-selector`、`--wait-for-url`）。
- 不要把 Chrome 浏览器 MCP / `chrome-devtools` 当成前端默认链路，除非用户明确指定。

## Evidence Levels & Honest Disposition

审稿与报告时严格区分**检查级别**、**实测状态**与**处置结论**，不混为一谈：

- **Level（级别）**：
  - `required`：用户明确要求、`DESIGN.md` 硬红线、真实数据/状态契约、控件可工作性与实渲染截图取证。
  - `default`：常规排布与控件选型默认规范；有明确场景依据（如 Brand Layer 柔光、扩展中心目录货架卡片）时可按作用域保留并说明。
  - `advisory`：`page-debug` 输出的物理几何辅助诊断（如缩放后小字号、紧凑热区提示等数值筛查）。
- **Status（状态）**：`pass | fail | not_tested`。缺浏览器或服务不可达必须标为 `not_tested`，**严禁把未测试标为 `pass`**。
- **Disposition（处置）**：`advisory` 告警用于辅助定位真实遮挡、溢出或阅读障碍；若目视确认属已批准紧凑设计（`intentional choice`），如实保留测量值并说明原因，**严禁为了清空 `advisory` 计数去裸覆写 `.ant-*` 破坏组件边界**。

## Visual Critique Hard Gate

凡涉及**页面布局、组件排布、文案密度、有框/无框控件、壳层、浮层、响应式、主题或局部样式**的可见 UI 改动，交付前默认必须通过本地 dev/preview 或远端实渲染截图完成视觉自审；**仅纯非视觉逻辑改动**（DTO、hook、store、纯单测）可明示跳过。

### Required Viewports & States
1. **桌面端首屏**（如 `--viewport 1440x900`，核对导航、双层页头、筛选与主内容首屏）。
2. **桌面端滚动下方区域**（页面超一屏时，核对下方内容节奏与对齐）。
3. **移动端 `--viewport 390x844t`**（核对单列降级、筛选折行、Drawer 全宽、画布诚实降级与零横向溢出）。
4. **关键交互态与主题兼容性**（涉及 Drawer、Modal、Popover、空态/错误态时补打开态检查；涉及局部自定义颜色样式时确认其引用 `var(--*)` 未写死色值）。

### Pre-Delivery 8-Point Visual Checklist
- [ ] **首屏直奔任务与信息唯一（UI DRY）**：按用户问题链突出核心定性与主任务，低频维护元数据已折叠或入次级 Tab；无 DTO 字段直出大表、无无关空协议字段、无同屏重复状态横幅或重复价格卡片，无删减残留空隙（residual gaps）。
- [ ] **零交互文字碰撞与零遮挡**：无文字与按钮/图标重叠，无控件热区被意外浮层遮挡，无按钮或短标签异常折成两字两行。
- [ ] **圆润质感、一层图底与有框/无框层次和谐**：圆角温润统一；抽屉内浅底（`--bg-page`）贴边铺满托起单层无阴影纯白模块（无沙箱外圈内嵌白边）；同区主 CTA `<= 1`，辅助动作无框降噪、收尾关键入口有框锚定，无按钮墙、无新注侧边彩条、无假 `LIVE` 红点或 `Card` 套 `Card`。
- [ ] **排版与数字对齐**：字号档位收敛（3–4 档），数字/计数/耗时/价格列使用 `tabular-nums`，无裸露原始 ISO 时间戳，无难以辨认的 CJK `<12px` 缩放细字。
- [ ] **局部样式隔离与主题变量合规**：局部 `.css` 使用独立前缀，激活态/高亮态消费主题 CSS 变量，未污染相邻无关页面。
- [ ] **导航、表头与滚动唯一**：桌面顶栏不异常折行，页面与主列表/货架视口无双滚动条，无整页水平滚动溢出。
- [ ] **浮层可逆、等比反馈与主题弹窗统一**：Drawer/Modal/Popover 标题、滚动区与底部动作分离清楚；瞬态成功反馈用 `message` 轻消息而非塞页面 `<Alert>` 横幅；确认弹窗继承宿主主题（零浏览器原生 `window.confirm / alert`），无调试文本或无解释原始 JSON。
- [ ] **容器自适应与移动端诚实降级**：抽屉窄化及 `390×844` 下 `@container` 多列模块真实折为单列自然排布，无水平溢出或关键操作裁切。

### Single-Pass Remediation
审稿发现真实视觉或交互缺陷，在最近页面/组件 owner **单轮集中修复**后重拍受影响视口确认通过，再进入交付。

## Execution Rules & Fallback

- 标准取证命令示例：
  - 桌面快照：`node scripts/node/page-debug/cli.js snapshot <route> --viewport 1440x900 --wait-for-selector <selector>`
  - 移动快照：`node scripts/node/page-debug/cli.js snapshot <route> --viewport 390x844 --wait-for-selector <selector>`
- 自定义 Playwright 脚本必须复用 `scripts/node/page-debug/auth.js` 的临时 session owner 并在 `finally` 调用 `dispose()`，禁止直接调用 `/api/public/auth/sign-in`。
- `snapshot` 完成后检查 `meta.json`（含 `pageErrorCount`、`advisoryDiagnostics`）、`page.png` 与 `console.ndjson`；环境受限无法截图时显式标为 `not_tested / 未验证` 并说明原因。
