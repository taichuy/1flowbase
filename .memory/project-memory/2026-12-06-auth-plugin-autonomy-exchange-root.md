---
memory_type: project
topic: 认证插件对外协议自治与底座内部认证交换权限（AuthenticationExchangeV1）重构
summary: 已完成并合入 dev（2c81c0f5a）与官方插件仓 main（b738f0b4）：移除 API_AUTH_PUBLIC_ORIGIN 与底座 OAuth 硬编码，对外认证与表单全归插件自治，公开路由改为 /api/public/auth/entries/:login_entry_id/*action，底座开放 authentication.exchange 与 AuthenticationExchangeV1，@taichuy/github-login 升级至 v0.1.3。
created_at: "2026-12-06 15"
updated_at: "2026-12-06 17"
decision_policy: verify_before_decision
scope:
  - 1flowbase/api
  - 1flowbase/web
  - 1flowbase-official-plugins/runtime-extensions/@taichuy/github-login
---

# 谁在做什么与动机

- **谁在做什么**：主控 Root Agent 协同远端 Codex（`gpt-6.2-astra`, `medium`, `danger-full-access`）与本地前端实现，完成了两层 Issue Tree（`1flowbase` 底座改造 + `@taichuy/github-login v0.1.3` 升级）开发、独立集中 QA 签核、双端 `dev` 分支同步与线上插件打包发布。
- **为什么这样做**：消除全局环境变量 `API_AUTH_PUBLIC_ORIGIN` 单点耦合与全系统共用单一回调路径 `/api/public/auth/external/callback` 的缺陷，解除底座对具体 OAuth 2.0 PKCE 协议的硬编码侵入。
- **决策背后动机**：确立微内核职责边界——对外认证协议与配置表单 100% 归插件自治，底座仅提供按认证器实例隔离的透明公开转发路由 `/api/public/auth/entries/:login_entry_id/*action`，并开放受 `authentication.exchange` 权限管控的 `AuthenticationExchangeV1` 内部统一认证交换服务（统一结算公开登录/注册/邀请、个人安全中心绑定与改密核身 `intent_ticket`，原始 `session_id` 永不进入插件子进程）。无固定截止日期；如线上生产/演示容器升级宿主版本，安装 `@taichuy/github-login v0.1.3` 并在认证中心填写各认证器独立的 `public_origin` 后生效。

## Control Ledger

- **最终结果与已结算 Root AC**：
  - AC-1（已验证通过）：彻底移除 `API_AUTH_PUBLIC_ORIGIN`（含源码、`.env.example`、CI workflows 与 native-release 脚本）、旧 `/api/public/auth/external/{start,callback}` 路由与底座 `callback_url` 特殊劫持；零新增第三方依赖；远端 `7600` 端口观察进程全程零触碰。
  - AC-2（已验证通过）：公开网关路由切换为 `GET|POST /api/public/auth/entries/:login_entry_id/*action`（OpenAPI、Endpoint Catalog、Event Center 目录与 HTTP Trace 查询串脱敏全对齐，`flowbase_ext_auth_*` 插件 Cookie 按入口隔离），`copy_login_entry` 为外部认证器分配独立 `connection_id` 并重封密钥信封。
  - AC-3（已验证通过）：新增 `AuthenticationExchangeV1` Host Service 与 `authentication.exchange` 权限，支持单次调用内交换登录会话（宿主出口挂载 `HttpOnly` Cookie）、外部身份绑定与改密核身证明。
  - AC-4（已验证通过）：前端 `SchemaFormDrawer` 支持只读 `value_template`（含 `{{id}}` 上下文与末尾斜杠归一化）实时预览与一键复制，`SettingsAuthCenterSection` 对空 `public_origin` 预填当前站点 Origin 草稿，`redirectToExternalLogin` 切换至 `/api/public/auth/entries/:id/start`。
  - AC-5（已验证通过）：`@taichuy/github-login` 升级至 `0.1.3`（复用 `runtime_extension_sdk::sha256_digest` + `PluginEphemeralV1` + `HttpEgressV1` + `AuthenticationExchangeV1`），真实打包安装至宿主运行态通过双实例独立回调、跨实例防串改与无泄露观测验证，并推送 `1flowbase-official-plugins` 触发线上多架构发布打包。
- **已合入基线**：
  - `1flowbase` `dev`（本地 Windows 与远端 `taichuy-dev` 及 `origin/dev` 均已同步）：`2c81c0f5a46590d5ce80f399c9783e81e06c2dc6`
  - `1flowbase-official-plugins` `main`（已推送 `origin/main` 并触发 `provider-release`）：`b738f0b4dae667a89186b07a2c65fcbaca786954`
- **Observation counters**：`first_batch_pass=false` / `fix_packets=3` / `build_packets=3` / `needs_split_count=0` / `assembly_conflict_count=0` / `agent_contexts=6` / `qa_cycles=4` / `status=VERIFIED`
