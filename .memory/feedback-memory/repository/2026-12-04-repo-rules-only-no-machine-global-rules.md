---
memory_type: feedback
feedback_category: repository
topic: 仅维护仓库内规则，且共享组件与跨包公共约定采用 Skill references 渐进式加载
summary: 作为项目维护者，禁止写机器主目录全局规则文件，也不在 shared/、packages/ 下建过细的局部 AGENTS.md 写死实现；AGENTS.md 与主 SKILL.md 只保留精简目录边界与触发索引，共享组件选型、全局主题链路与跨包约定放入 frontend-development/references/ 按任务信号渐进式加载。
keywords:
  - global-rules
  - progressive-disclosure
  - AGENTS.md
  - shared-components
  - packages
  - frontend-development
match_when:
  - 用户询问或要求配置“全局规则”“共享组件约定”“公共包约定”
  - 准备在子目录新增过细 AGENTS.md 或把大量细节塞入主 SKILL.md / web/AGENTS.md
created_at: 2026-12-04 20
updated_at: 2026-12-04 20
last_verified_at: 2026-12-04 20
decision_policy: direct_reference
scope:
  - AGENTS.md
  - web/AGENTS.md
  - .agents/skills/frontend-development
---

# 仓库内规则与渐进式加载边界

## 规则

1. **只维护仓库内规则**：禁止向 `~/.gemini/GEMINI.md`、`~/.codex/AGENTS.md`、`~/.claude/CLAUDE.md` 等机器主目录写入规则。
2. **不建过细子目录 `AGENTS.md` 写死细节**：不在 `web/app/src/shared/` 等目录新建琐碎局部 `AGENTS.md` 限制演进；`web/AGENTS.md` 只保留顶层目录职责与少量真不变量。
3. **共享组件与跨包公共约定走渐进式加载（Progressive Disclosure）**：
   - 主 `SKILL.md` 只保留主流程、核心边界与按任务信号的触发路由表，不内联具体组件清单或长篇细节；
   - 高频共享组件选型约定、全局主题派生链路（`packages/ui` → `shared/theme` → `styles/tokens.css`）及 `web/packages/*` 跨包公共契约，统一放入 `frontend-development/references/`，仅在任务命中对应信号时按需读取。

## 原因

常驻 `AGENTS.md` 或主 `SKILL.md` 塞满细节会污染无关任务上下文，过细的子目录 `AGENTS.md` 又容易把公共层写死；按任务信号条件读取 `references/` 能兼顾仓库自包含治理、低上下文消耗与演进灵活性。

## 适用场景

- 维护前端/后端共享组件、公共包、全局主题与跨模块规则时的文档归属决策。
