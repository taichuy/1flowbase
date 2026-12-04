# Mathematical Frontend Engineering

## Purpose & Occam's Razor Gate

数学在 `1flowbase` 前端用于三个目的：**明确边界不变量（消除硬编码魔数与布局抖动）**、**零外部依赖实现克制流畅的视觉/动效/换肤**、**用可证明的图论与调度模型优化分包和首屏**。

- **何时不用（奥卡姆剃刀）**：普通表单、管理表格、双栏分区与卡片网格，直接用原生 CSS Normal Flow / Flexbox / Grid（如 `minmax(0, 1fr)`、`repeat(auto-fill, minmax(300px, 1fr))`）一步到位；**严禁为常规静态布局引入 ResizeObserver + JS 像素计算或未经授权的第三方动画/布局库**。
- **何时必用**：命中动态主题色彩派生、视口钳制、拖拽命中分区、画布自动排布/防重叠、Brand Layer 程序化动效、生产 chunk 划分与空闲预热时，复用下方已验证数学模型与仓库真值实现。

---

## 1. 色彩空间变换与动态主题对比度求解

- **真值入口**：[theme-derivation.ts](../../../../web/packages/ui/src/theme-derivation.ts)、[app-theme-provider.tsx](../../../../web/packages/ui/src/app-theme-provider.tsx)
- **数学模型**：
  - 将 `SystemThemeSeed`（`primary_color`、`accent_color`、`bg_page`、`button_style: 'soft' | 'solid'`）转换至 HSL 空间 $(h, s, l)$，通过明度/饱和度受控偏移生成柔底 `primarySoft`（$l = 0.94, s \le 0.65$）与悬浮态 `primaryHover`（$\text{clamp}(l + 0.06, 0.25, 0.62)$）。
  - 基于 WCAG 相对亮度 $L = 0.2126 R_{\text{lin}} + 0.7152 G_{\text{lin}} + 0.0722 B_{\text{lin}}$ 与对比度公式 $C(a, b) = \frac{\max(L_a, L_b) + 0.05}{\min(L_a, L_b) + 0.05}$，单调递减明度求解满足 $C \ge 4.5$ 的可读文本色 `readableOn(color, bg, 4.5)`，并自动判定 `solid` 按钮前景取白字或深色字。
- **开发边界**：业务页面局部 `.css` 消费派生后的 `:root` CSS 变量；Canvas 绘制通过 `getComputedStyle(document.documentElement)` + `MutationObserver` 同步读取主题变量，不写死默认翡翠绿。

---

## 2. 空间几何、防抖拖拽投影与碰撞消解

- **真值入口**：
  - 视口钳制：[window-workspace-geometry.ts](../../../../web/app/src/shared/ui/window-workspace/window-workspace-geometry.ts)
  - 拖拽投影：[projection.ts](../../../../web/app/src/features/frontstage/lib/navigation-drag/projection.ts)
  - 画布拓扑与防重叠：[layout.ts](../../../../web/app/src/features/agent-flow/lib/document/transforms/layout.ts)、[container-geometry.ts](../../../../web/app/src/features/agent-flow/lib/document/transforms/container-geometry.ts)
- **核心不变量**：
  1. **闭区间视口投影（Clamping）**：浮动窗口、可调宽 Drawer/Dock 尺寸与位置统一通过 $\text{clamp}(x, x_{\min}, x_{\max})$ 投影至扣除安全边距与顶栏 inset 后的有效视口，保证标题拖拽条始终可见可抓。
  2. **稳定原边界归一化区间命中（消除拖拽震荡）**：树节点或列表拖拽判定 `before | inside | after` 时，**必须在未位移的原始行几何边界 $[s, s + w]$ 上计算归一化比例** $r = \frac{p - s}{w}$（如容器节点 $r \in (0.28, 0.72) \Rightarrow \text{inside}$，否则以 $0.5$ 二分前后），严禁拿插入预览槽后的动态坐标做命中测试导致正反馈高频跳变。
  3. **网格量化 + DAG 泳道传播 + 2D AABB 最小平移消解（MTV）**：画布自动整理先按 `Math.round(v / GRID) * GRID` 对齐网格并传播工具挂载泳道不动点，再用 2D 轴对齐包围盒（AABB）重叠检测沿 Y 轴施加最小平移向量做有界迭代消解，避免死循环。
  4. **同心圆角几何基准**：圆角内盒紧贴圆角外盒边角时，起始内圆角按 $r_{\text{inner}} = \max(0, r_{\text{outer}} - d)$（$d$ 为内缩间距）对齐视觉曲率中心。

---

## 3. 程序化视觉与物理动效（零第三方动画库）

- **真值入口**：[leaf-motion.ts](../../../../web/app/src/features/auth/components/hero/leaf-motion.ts)、[HeroArtwork.tsx](../../../../web/app/src/features/auth/components/hero/HeroArtwork.tsx)
- **数学模型**：
  - **伪 3D 透视投影**：以深度 $z \in [0.05, 1.0]$ 线性映射粒子尺寸缩放 $s(z) = 0.3 + 0.7z$、水平面 Y 轴位置与水波椭圆纵轴透视比 $p_y(z) = 0.12 + 0.18z$（远景扁平、近景饱满）。
  - **波包叠加与阻尼动力学**：落水涟漪采用三环同心椭圆波包并按半径比线性衰减透明度；鼠标扰动与入水阻力采用指数速度衰减 $v_{t+1} = \gamma v_t$（$\gamma \in [0.90, 0.94]$）与正弦相位飘落，路径过渡使用三次贝塞尔曲线。
- **开发边界**：Canvas 必须乘 `window.devicePixelRatio` 保证高清屏锐利，组件卸载时完整回收 `requestAnimationFrame`、`resize` 监听与 `MutationObserver`；常规 Product Layer 界面保持克制 CSS `transform / opacity` 过渡，不把 Brand Layer 粒子复制到后台管理页。

---

## 4. 模块依赖商图、Tarjan 无环门禁与加载调度

- **真值入口**：[scenario-chunk-planner.ts](../../../../web/app/build/scenario-chunk-planner.ts)、[sign-in-visual-boundary.ts](../../../../web/app/build/sign-in-visual-boundary.ts)、[authenticated-prewarm.ts](../../../../web/app/src/features/auth/lib/authenticated-prewarm.ts)
- **核心机制**：
  1. **场景共现商图等价类（$Q = G / \sim$）**：按真实用户场景（匿名登录、认证壳层、前台页树、低代码宿主、后台设置表格）的共现关系归并模块，严禁按“固定文件大小/模块个数”拍脑袋切包；重型按需库（`echarts`、`monaco`、`markdown`）保持动态边界与 `includeDependenciesRecursively: false`，防止反向吞并共享叶子模块。
  2. **Tarjan $O(|V| + |E|)$ 强连通分量无环门禁**：`assertAcyclicChunkGraph` 在生产 `generateBundle` 阶段校验静态 chunk 导入图严格为 DAG（`Cyclic SCCs = 0`），从编译期根除 CJS/ESM 循环绑定导致的运行时 `undefined` 崩溃。
  3. **FNV-1a 确定性哈希分片**：非首屏按需图标按 `fnv1a32(iconName) % 4` 稳定映射到固定分片，消除上千个 `<5 KB` 微包排队。
  4. **效用分层 SPT + $K=1$ BDP 预热与单调过渡**：认证后增量预热按场景优先级做集合差，同层内按字节升序（Shortest-Processing-Time First）排队，空闲时受控并发注入低优 `modulepreload`，登录表单提交瞬间递增 `prewarmEpoch` 暂停让路；页面切换在单区域最多发生一次从稳态占位到真实内容的单调收敛。
- **验证入口**：改动路由懒加载、重型库引入、`vite.config.ts` 或 `web/app/build/*` 时，必须运行 `pnpm --dir web/app build`（验证 Tarjan DAG 与 `SIGN_IN_BUDGET`）与 `node scripts/node/vite-lazy-deps-gate/cli.js`；需分析生产包分布时用 `node scripts/node/production-bundle-profile/cli.js`。
