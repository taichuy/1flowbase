# Mathematical Frontend Engineering

## Purpose & Occam's Razor Gate

数学在前端不是固定的几个历史公式，而是面对**任意未知布局、交互、动效、状态或构建性能问题**时的通用建模工具：用最少的状态变量和可证明的不变量明确开发边界、消除魔数抖动，并在零新增第三方依赖下实现流畅效果与确定性分包。

- **Occam's Razor（何时直接用原生 CSS 止步）**：常规一维/二维静态布局、流式折行与等比伸缩，CSS Normal Flow / Flexbox / Grid / 原生 `clamp()` / `minmax()` 本身就是完备的声明式约束求解器——直接用 CSS 表达即停，**严禁为普通表单或静态列表硬加 `ResizeObserver` + JS 坐标测量**。
- **When to Model Mathematically（何时启用数学建模）**：一旦出现以下任一信号——① 需要手调第 3 个像素/时间魔数；② 拖拽、缩放、吸附或滚动出现正反馈闪烁抖动；③ 需要跨任意自定义颜色保证可读性；④ 需要无外部动画库实现自然物理/空间动效；⑤ 大列表、依赖图或网络预热出现卡顿、循环依赖或请求风暴——立即按下方通用四步法建模。

---

## Universal Four-Step Modeling Workflow

无论遇到什么具体前端新需求，统一沿以下四步推导，不死背固定常数：

```text
Step 1: Define Variables & Invariants
  提取输入量 x ∈ X（指针坐标、滚动偏移、深度 z、色相种子、模块边集 E）
  声明输出必须恒满足的不变量 I(y)：
    - Boundedness（不越出视口/容器）
    - Input-Output Decoupling（命中判定源不随预览态自激震荡）
    - Monotonicity（过渡单向收敛，不反复跳变）
    - Acyclicity（静态依赖有向图零环路）
    - Perceptual Floor（字号与对比度下界可读）
        ↓
Step 2: Map Problem Archetype to Canonical Structure
  按下方矩阵匹配最简数学结构 / 经典算法（O(1) 公式或 O(|V|+|E|) 线性图算法）
        ↓
Step 3: Choose Lowest-Cost Execution Surface
  CSS 变量 / 原生函数 > 纯函数 TS 几何映射 > 合成层 transform/opacity > Canvas DPR 循环 / 构建期插件
        ↓
Step 4: Verify Extremes & Degenerate Cases
  验证极小视口(390px)、空数据、超长文案、0 时长动效(prefers-reduced-motion)与构建静态闭包门禁
```

---

## Frontend Problem-to-Mathematics Matrix

遇到新场景时，按**问题同构型**检索对应数学工具族并自行推导参数：

| 前端问题同构型（含未知新场景） | 通用数学结构 / 算法族 | 核心不变量与工程收益 |
| --- | --- | --- |
| **有界定位、分栏拖拽、时间轴缩放、浮动面板** | `Closed-Interval Projection`（$\text{clamp}(x, \min, \max)$）、仿射变换 $y = ax + b$、对数缩放 | 任何视口 resize 或极端拖拽下控制柄与内容永不丢失越界 |
| **拖拽排序、树节点移入/前后插、磁吸对齐** | `Stable-Domain Normalized Partition`（在**未位移原始边界** $[s, s+w]$ 上算 $r=(p-s)/w$ 分区）、网格量化 $\text{round}(x/g)\cdot g$ | 彻底消除“预览槽位移改变命中盒 → 命中反转 → 高频闪烁”的自激震荡 |
| **画布自动排布、多浮窗避让、密集标注防遮挡** | `DAG Topological Layering`、2D `AABB` 包围盒重叠判定 + `Minimum Translation Vector (MTV)` 有界迭代消解 | 节点/浮层不重叠、连线层次清晰，且有界迭代保证确定性终止 |
| **嵌套圆角、光学对齐、高分屏锐利绘制** | 同心曲率 $r_{\text{inner}} = \max(0, r_{\text{outer}} - d)$、`devicePixelRatio` 矩阵缩放 | 消除内外框拐角厚薄不均与 Retina 屏幕 Canvas 模糊 |
| **自然手势回弹、粒子/波纹氛围、路径引导动画** | `Damped Difference Equation`（$v_{t+1} = \gamma v_t$ 指数阻尼 / 临界阻尼弹簧）、三次 Bezier / 样条、伪 3D 透视线性插值 | 零第三方动画库（无 GSAP/Framer 体积负担），帧率稳定且物理质感自然 |
| **大列表/大表格/长画布按需虚拟化渲染** | `Sliding Interval Intersection`（计算视口区间 $[y_0, y_1]$ 与前缀和偏移二分查找 $O(\log N)$ 求交集） | DOM 节点数与总数据量 $N$ 解耦，消除大数据量首帧主线程卡死 |
| **动态主题换肤、暗亮色阶派生、状态可读性** | `Color Space Transform`（HSL / OKLCH）+ WCAG 相对亮度对比度不等式单调求解 $C(c_{\text{fg}}, c_{\text{bg}}) \ge \tau$ | 用户任选种子色或切换 `soft / solid` 按钮时，全站文字与边框对比度恒达标 |
| **模块拆包、懒加载边界、预热排队、流式节流** | `Quotient Graph`（场景共现商集 $Q=G/\sim$）、`Tarjan SCC` 严格 DAG 校验、确定性哈希取模、`SPT` 最短处理时间优先队列 | 编译期根除 CJS/ESM 循环绑定崩溃，消灭上千微包排队与首屏带宽争抢 |

---

## Reference Implementations in Repository (Examples Only)

以下文件只是本仓将上述通用方法落地后的**参考范例（非限定清单）**；改动这些领域时直接复用其 owner，开发其他新领域时沿用同套推导逻辑：

1. **动态主题色彩对比度求解示例**：[theme-derivation.ts](../../../../web/packages/ui/src/theme-derivation.ts)（HSL 变换 + WCAG 对比度 4.5 单调搜索派生 `:root` CSS 变量与 `ConfigProvider` token）。
2. **空间钳制、稳定域拖拽投影与 AABB 消解示例**：
   - 视口闭区间钳制：[window-workspace-geometry.ts](../../../../web/app/src/shared/ui/window-workspace/window-workspace-geometry.ts)
   - 树拖拽稳定原边界三段比例投影：[projection.ts](../../../../web/app/src/features/frontstage/lib/navigation-drag/projection.ts)
   - 画布网格量化、泳道不动点与 2D AABB+MTV 消解：[layout.ts](../../../../web/app/src/features/agent-flow/lib/document/transforms/layout.ts)
3. **伪 3D 透视投影与阻尼波包动效示例**：[leaf-motion.ts](../../../../web/app/src/features/auth/components/hero/leaf-motion.ts)、[HeroArtwork.tsx](../../../../web/app/src/features/auth/components/hero/HeroArtwork.tsx)（深度 $z$ 线性尺度与椭圆纵轴压缩、指数阻尼、DPR 适配与 `MutationObserver` 读取主题变量）。
4. **场景共现商图、Tarjan 无环门禁与分层 SPT 预热示例**：[scenario-chunk-planner.ts](../../../../web/app/build/scenario-chunk-planner.ts)、[sign-in-visual-boundary.ts](../../../../web/app/build/sign-in-visual-boundary.ts)、[authenticated-prewarm.ts](../../../../web/app/src/features/auth/lib/authenticated-prewarm.ts)（改动懒加载/分包时跑 `pnpm --dir web/app build` 与 `node scripts/node/vite-lazy-deps-gate/cli.js` 验证 `Cyclic SCCs = 0`）。
