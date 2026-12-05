---
memory_type: project
topic: 前端单调无环商图（DAG）生产封包、生命周期幂等自愈与构建流水线加速
summary: 按用户批准的“平衡”方案完成前端三阶段优化：内置 Tarjan 强连通分量无环门禁清零 7 处生产分包环（含修复 /route/pages/01a073f4-2d92-76b0-b258-f5642eede7f4 的 ShellSurface 与 useCountUp 崩溃），生产 JS 分片由 1921 降至 413（-78.5%），settingsSystemRuntime 静态闭包下降 1.18 MB（-36.5%），构建耗时由 55.08s 降至 9.00s，vite dev 冷就绪降至 663ms。
keywords:
  - scenario-chunk-planner
  - tarjan-scc
  - dag-bundling
  - shell-surface
  - lazy-retry
  - static-compression
match_when:
  - 调整 web/app/build/scenario-chunk-planner.ts 或 scenario-demand/manifest.ts 分包规则
  - 排查生产构建 CJS/ESM 未初始化绑定、路由懒加载切版异常或 vite dev 内存膨胀
created_at: 2026-12-04 03
updated_at: 2026-12-04 03
last_verified_at: 2026-12-04 03
decision_policy: verify_before_decision
scope:
  - web/app/build
  - web/app/src/app
  - web/app/src/app-shell/shell-surfaces
  - docker/web/nginx.conf
---

# 前端单调无环商图（DAG）生产封包、生命周期幂等自愈与构建流水线加速

## 时间

`2026-12-04 03`

## 谁在做什么

根据用户确认的“平衡”方向（保留 `vite dev` 热更新、重点优化编译后生产环境体积/分包/流畅度且零新增第三方依赖），在本机 `e:\code\taichuCode\1flowbase` 与远端 `/home/taichuy/git/1flowbase`（`dev`）完成生命周期加固、单调无环商图切分与构建缓存并发改造，并通过真实后端预览实渲染与门禁闭环验证。

## 为什么这样做

遵循“功能完整性 > 稳定性 > 性能 > 可演进性”与数学优先原则：
- **严格 DAG 商图不变量**：在 Rolldown 中，若 `includeDependenciesRecursively: false` 分组捕获动态入口包装层而将其 CJS 依赖留在门面 chunk，会形成双向静态导入环 $C_E \leftrightarrows G$，导致 ESM 拓扑求值触发未初始化绑定（如 `undefined.useCountUp`）。在 `scenarioChunkManifestPlugin` 内置 Tarjan $O(|V| + |E|)$ 强连通分量检查 `assertAcyclicChunkGraph`，强制生产静态 chunk 图 `Cyclic SCCs = 0`。
- **秩-1 等价类归并与反向拓扑隔离**：将非首屏图标按 FNV-1a 确定性映射为 4 个分片，合并多语言、工具库与编辑器核心，下沉 `charts/lifecycle` 至 `shell-core` 并异步化 `RuntimeMetricsChartSurface`、`ApplicationRunViewerShadowStyles`、`FormMarkdownContent`，剔除 Vditor 重复未压缩包与 `.development.js`。
- **内容寻址构建缓存与生命周期自愈**：`native-module-declarations` 按 lockfile+manifest 哈希缓存落盘并仅监听 2 个包清单文件；`static-assets/compression` 采用有界 `worker_threads` + `sha256` 磁盘缓存；`ApplicationBootBoundary` 以 `key={sessionStatus}` 自动复位，`lazyRetry` + `vite:preloadError` + Nginx `/assets/` `404` 保障发版切版自愈。

## 为什么要做

线上与预发排障暴露出 `/route/pages/01a073f4-2d92-76b0-b258-f5642eede7f4` 壳层桥接与生产 CJS 互操作崩溃、登出世代报错、`dist` 碎片化（1,921 个 JS、6,283 个文件）、单线程 Brotli 11 压缩拖慢构建至 55s 以及 `vite dev` 监听全量 `node_modules` 导致 4 GiB 内存占用。

## 截止日期

已于 `2026-12-04 03` 在本机与 `taichuy-dev` 完成编译、单测、全仓 `react-doctor`（1246 reviewed / 0 findings）及 Playwright 生产预览实渲染闭环。

## 决策背后动机

用编译期可证明的图论不变量（零环 DAG + 场景静态闭包门禁）替代经验式手工拆包，在不引入任何新第三方依赖且严格守住 `SIGN_IN_BUDGET` 的前提下同时解决生产运行稳定性、分包碎片化与构建效率问题。
