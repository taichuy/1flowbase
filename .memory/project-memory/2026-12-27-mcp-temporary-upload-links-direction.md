---
memory_type: project
topic: MCP 预授权一次性文件上传链接（严格只认 ?origin= 参数）
summary: 用户确认取消 Host/X-Forwarded-Proto 猜测，严格只认 ?origin= 参数生成 upload_url（缺失时返回明确提示词要求配置 ?origin=），前端客户端配置弹窗默认生成带 ?origin= 的 MCP URL。
keywords:
  - mcp
  - file-upload
  - upload-links
  - origin-query
  - temporary-file
  - multipart
match_when:
  - 修改或审查外部 MCP 客户端文件上传能力与客户端连接配置生成
  - 调整 files.upload_links.create、/api/public/files/upload 或 upload_origin_required 错误提示
created_at: 2026-12-27 23
updated_at: 2026-12-28 09
last_verified_at: 2026-12-28 09
decision_policy: verify_before_decision
scope:
  - api/crates/control-plane/src/file_management
  - api/crates/api/console-interaction/src/routes/files.rs
  - api/crates/api/console-interaction/src/routes/files/public
  - api/crates/api/mcp/src/routes/mcp_protocol.rs
  - api/crates/api/kernel/src/contracts/error_response.rs
  - web/app/src/features/settings/components/mcp-management/McpClientConfigurationModal.tsx
---

# MCP 预授权一次性文件上传链接（严格只认 `?origin=`）

## 时间

`2026-12-28 09`

## 谁在做什么

用户在审查多层 Nginx 反代场景后，明确要求调整为**严格只认 `?origin=` 参数**：
1. 服务端生成 `upload_url` 只认显式 `?origin=` 参数，彻底取消从 `Host` / `X-Forwarded-Proto` 请求头猜测地址；若请求缺失（或非法）`?origin=`，直接返回明确提示词告知需要配置 `?origin=` 参数。
2. 前端 MCP 客户端配置弹窗（通用 JSON / Codex / Claude Code / OpenCode）统一默认在生成的 MCP URL 中携带 `?origin=<window.location.origin>`。
3. 通过 `codex-commander` 指挥远端 `taichuy-dev`（`/home/taichuy/git/1flowbase`）`gpt-6.3-astra`（`medium`）重整实现并开启 6 分钟定时巡检。目前前后端代码、单测/集成测试及 `7800` 真实运行态 `curl` 端到端实测均已通过（变更干净保留在远端 `/home/taichuy/git/1flowbase` 工作树待检视/合入）。

## 为什么这样做

外层用户自建 Nginx 若未透传 `Host $http_host` 或 `X-Forwarded-Proto`，基于请求头回退猜测会静默返回错误的 `http://127.0.0.1:...` 内网地址误导 AI。改为严格只认客户端 URL 上的 `?origin=` 并在缺失时返回清晰提示词，可彻底消除静默错误地址，同时避免污染内部通用调度器 Header 转发。

## 为什么要做

让外部具备本机命令行能力的 AI 客户端在任意多层 Nginx 反代拓扑下，都能稳定获取 100% 正确的单次 `upload_url` 并通过 `multipart/form-data` 原生上传文件至 `1flowbase`。

## 截止日期

`2026-12-28 23`（本轮开发与实测闭环）。

## 决策背后动机

用显式契约替代脆弱的网关请求头猜测，失败时快速明确报错提示而非返回错误内网链接，同时由前端配置生成弹窗自动带入 `window.location.origin` 保持零心智负担。
