# Frontend Browser Verification & Visual Critique

## Default Toolchain

- 前端页面的浏览器打开、检查、截图和交互复现，默认使用 `Playwright`。
- 只给一个前端路由，且需要自动登录、等待稳定态、导出截图 / 控制台 / `html/css/js` 证据时，默认使用 `node scripts/node/page-debug/cli.js`；当前入口与选项见 [scripts/README.md](../../../../scripts/README.md)。
- 不要把 Chrome 浏览器 MCP / `chrome-devtools` 当成前端默认链路，除非用户明确指定。

## Visual Critique Hard Gate（可见 UI 改动默认硬门禁）

凡涉及**页面布局、组件排布、文案密度、交互控件、壳层、浮层、响应式、主题或样式**的可见 UI 改动，交付前默认必须通过本地 dev/preview 或远端 `taichuy-dev` 实渲染截图完成视觉自审；**仅纯非视觉逻辑改动**（DTO、hook、store、纯单测、纯 i18n key 映射）可明示跳过。

### 必采视口与状态
1. **桌面端首屏**（真实桌面视口高度，核对导航、页头、筛选与主内容首屏）。
2. **桌面端滚动下方区域**（页面高度超一屏时，核对下方表单/表格/页脚是否保持一致节奏与对齐）。
3. **移动端 `390×844`**（核对单列、筛选折行、Drawer 全宽、画布诚实降级与无横向溢出）。
4. **关键交互态**（本轮改动涉及 Drawer、Modal、Dropdown、空态或错误态时，补对应打开态截图）。

### 交付前 8 项视觉审稿清单（直接目视 `page.png` 逐项核对）
- [ ] **首屏直奔任务**：控制台/工作区零营销头图，主标题、筛选与主内容边界清楚。
- [ ] **零交互文字碰撞**：无文字与按钮/图标重叠，无长说明挤占操作区，无按钮文字异常换行或截断。
- [ ] **控件与装饰克制**：同区主 CTA `<= 1`，无并排带框按钮墙，无无交互装饰性胶囊/边框 Tag，无 `Card` 套 `Card`。
- [ ] **排版与数字对齐**：字号档位收敛（3–4 档），正文/列表字号一致，数字/计数/时间列使用 `tabular-nums`，无难以辨认的 `<12px` 细字。
- [ ] **留白与呼吸感**：间距节奏统一（4/8/12/16/24px），既不挤压成团也不出现无意义大块空白。
- [ ] **导航、表头与滚动唯一**：桌面顶栏单行不折行，页面与主表格无双滚动条，无横向溢出。
- [ ] **浮层与反馈态清晰**：Drawer/Modal 标题、滚动内容与底部动作栏分离明确；加载、空态、错误态可读且无调试/原始 JSON。
- [ ] **移动端诚实降级**：`390×844` 下单列排布自然，无水平滚动溢出、无显示文字裁切。

### 单轮集中修复
审稿发现任何上述问题，在**单轮集中修复**后重拍受影响视口确认通过，再进入交付；不在未复查截图的情况下声称“已修复”。

## Execution Rules

- 优先复用项目已有 `Playwright` 或 `style-boundary` 运行时验收链路。
- `page-debug` 用法优先级：
  - 需要结构化证据目录：`node scripts/node/page-debug/cli.js snapshot <route> --wait-for-selector ...`
  - 需要保留浏览器继续人工检查：`node scripts/node/page-debug/cli.js open <route> --wait-for-selector ...`
  - 只验证 root 登录链路：`node scripts/node/page-debug/cli.js login`
- 受保护页面与认证 API 使用 `page-debug` / `node scripts/node/tooling.js api-debug` 的临时 session owner。自定义 Playwright 流程复用 `scripts/node/page-debug/auth.js` 并在 `finally` 调用 `dispose()`，不要在临时脚本直接调用 `/api/public/auth/sign-in`；`open` 的会话在浏览器断开后回收。
- 页面存在规范化跳转或路由收敛时，补 `--wait-for-url <final-url>`；不要先假设最终 URL，先以当前运行态为准。
- 截图、点击、等待都应基于业务 ready signal（稳定文案、关键节点、页面主标题），而不是页面刚打开就直接操作。
- `snapshot` 成功后，按实际 `outputDir` 检查 `meta.json`、`page.png`、`console.ndjson`，需要 DOM / 资源证据时再读 `index.html`。`storage-state.json` 属于认证辅助产物，不作为报告证据或长期会话入口。
- 需要补充页面证据时，优先保留 `uploads/` 中的截图或失败证据，而不是只给口头判断。

## Fallback

- 若 Playwright 当前环境缺浏览器二进制、截图命令不可用或链路受限，先看已有 `tool-memory/playwright` 和 `style-boundary` 的已验证替代方案。
- 若 `page-debug` 失败，先读取它输出的错误 JSON 或已落盘证据，再决定是修等待条件、修路由假设，还是回退到更底层 Playwright 链路。
- 不要因为 Playwright 一次失败，就默认回退到 Chrome 浏览器 MCP。
- 等待条件、路由或运行环境仍无法满足时说明缺失证据并显式标为“未验证”；只要相关实现和环境未改变，不重复取证，不把受限截图写成页面验收通过。
