# Frontend Pressure Scenarios

## Use

修改 skill / AGENTS / `DESIGN.md` 或核查规则边界时，挑选受影响场景检查最终决策。以下为行为期望与反方边界，普通页面开发无需逐项重跑。

## Decision & UI Craft Scenarios

| 请求 / 事实 | 应产生的决策 | 反方样例 / 不能推出的结论 |
| --- | --- | --- |
| 新增一个类似扩展中心的模板/资产目录页 | 复用 `SectionPageLayout` / `SettingsSectionSurface` 结构，配双层页头（底线模式 + 圆润轻芯片/紧凑下拉）、无框刷新+带框主入口、`minmax(300px, 1fr)` 圆润 `12px` 单层卡片，并用同目录独立前缀 `.css` + `var(--*)` 主题变量自管样式 | 不把普通管理表单也做成卡片墙，也不在局部 `.css` 硬编码 `#00ab73` 或跑去改 `globals.css` |
| 工具栏有搜索框、刷新、检查更新和“上传/导入” 4 个控件 | 搜索用单体前缀图标框，刷新/检查用无框 `Button type="text"`，收尾“上传/导入”保留带框 `Button` 锚定边界 | 不拼成一排 3 个带框按钮墙，也不把所有按钮一律去框导致主次不分 |
| 用户在系统设置把主题切换成深蓝主色 + `solid` 实心按钮 | 页面通过消费 `:root` 动态主题变量与 Antd `ConfigProvider` 自动同步变色与实心按钮前景对比度 | 局部 `.css` 或 Canvas 粒子不得残留写死的翡翠绿 hex/rgba |
| 需要做一个普通双栏配置表单页 | 直接用原生 CSS Flex/Grid、`Section title` + `Divider` + `Form` 完成排布 | 不套用复杂 JS 几何测量（奥卡姆剃刀），也不引入外部样式/栅格生成器 |
| 需要做树目录拖拽排序（支持拖入组内与前后插入）或浮动工具窗 | 按 `mathematical-frontend.md` 在**原始稳定边界**计算归一化区间比例 `[0, 0.28] / (0.28, 0.72) / [0.72, 1]`，浮动窗用视口 `clamp` | 不拿插入预览槽后的动态坐标做命中测试造成高频闪烁，也不写死视口魔数像素 |
| 新接入一个重型可视化/编辑器依赖，或调整路由懒加载与 `scenario-chunk-planner.ts` | 保持动态 `import()` 边界，运行 `pnpm --dir web/app build` 确认 Tarjan `Cyclic SCCs = 0` 与 `SIGN_IN_BUDGET` 通过，并跑 `vite-lazy-deps-gate` | 不仅凭 `vite dev` 能打开就认定生产分包无 CJS/ESM 循环绑定崩溃，也不按固定文件大小胡乱切微包 |
| `page-debug` 输出某紧凑徽标 `advisory` 尺寸提示，但截图确认符合 `DESIGN.md` 紧凑规范且清晰可点 | 在报告中保留实测值，处置记为 `intentional choice`，不破坏既有组件 | 不为了把 `advisory` 清零而裸写 `.ant-*` 强改第三方组件内部高度或圆角 |
| 修改了页面布局与筛选栏，单测与 `tsc` 全绿 | 仍须走 `page-debug` 桌面（`1440x900`）与移动端（`390x844`）真截图审稿，单轮修完挤压或溢出 | 单测绿灯不等于视觉无碰撞；若环境无浏览器导致未截图，必须标为 `not_tested` 而非 `pass` |

## Contract Scenarios

| 请求 / 事实 | 应产生的决策 | 反方样例 / 不能推出的结论 |
| --- | --- | --- |
| 编辑角色：关闭 group 后保存，再重开 | 保留 strategy 与自定义 operations，按后端 contract 往返 | `enabled=false` 不等于清空配置 |
| 同 feature 中只授权一个 operation | 消费单接口 operation policy 和 catalog | 页面可见不代表同 feature 所有 API 都已授权 |
| SSE 断开且没有收到业务终态 | 记录连接状态，按既有接口恢复观察 / 查询 | EOF 或组件卸载不代表业务成功、取消或回滚 |
| 切换对象后旧请求才返回 | 旧请求不覆盖新上下文，清理归订阅 owner | 前端 abort 不证明后台取消 |
| i18n hygiene 提示跨 owner 重复 value | 按 owner 语义保留文案或评估稳定短词上提 common | 不为了消除 warning 擅自改写用户可见文案 |
