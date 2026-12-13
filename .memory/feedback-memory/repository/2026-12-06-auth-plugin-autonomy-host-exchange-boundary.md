---
memory_type: feedback
feedback_category: repository
topic: 认证插件与1flowbase底座边界：对外认证与表单全归插件自治，底座仅负责统一身份认证交换与权限门控
summary: 1flowbase底座不注入public_origin或callback_url等外部协议字段，也不承载具体OAuth协议细节；对外认证与表单参数全归插件自身声明，底座仅提供按认证器实例隔离的透明接入与开放内部统一认证交换权限。
keywords:
  - authentication
  - oauth
  - plugin-boundary
  - host-service
  - auth-center
  - callback_url
match_when:
  - 设计或修改认证中心、外部登录插件或 authentication_contract 契约
  - 判断认证表单参数、回调生成或认证状态应归属 1flowbase 底座还是插件
created_at: 2026-12-06 15
updated_at: 2026-12-06 15
last_verified_at: 2026-12-06 15
decision_policy: direct_reference
scope:
  - api/crates/extension-contracts
  - api/crates/api/kernel/src/host/authentication_runtime
  - api/crates/api/console-interaction/src/routes/identity/external_auth
  - api/crates/control-plane/src/auth
  - web/app/src/features/settings/pages/settings-page/SettingsAuthCenterSection.tsx
---

# 认证插件与 1flowbase 底座职责边界

## 时间

`2026-12-06 15`

## 规则

- `1flowbase` 底座**不**向认证插件统一注入 `public_origin`、`callback_url` 等具体外部认证协议宿主字段，也**不**使用全局环境变量 `API_AUTH_PUBLIC_ORIGIN` 或在底座内硬编码 OAuth 2.0 / PKCE 参数校验。
- 对外认证全流程与所需配置参数（如 OAuth 的公网地址、客户端密钥、回调说明，或短信/扫码/LDAP 的自有参数）全部由认证插件自身表单声明与处理，且回调地址按认证器实例（`login_entry_id`）独立隔离。
- `1flowbase` 底座仅负责开放受权限管控的内部统一认证交换能力：将插件已核实的外部身份兑换为 `1flowbase` 统一登录会话、外部账号绑定或安全核身凭证。

## 原因

- 不同认证插件的外部协议千差万别（OAuth 重定向、国内非 PKCE OAuth、SAML POST、扫码轮询、短信验证码、LDAP 等）；若底座强行注入 `public_origin` / `callback_url` 或代管 OAuth 协议，会把特定外部协议复杂度耦合进底座并阻塞非 OAuth 认证插件。

## 适用场景

- 外部认证契约（`1flowbase.authentication.provider`）重构、认证中心表单配置、`@taichuy/github-login` 等登录插件设计及内部认证交换 Host Service 权限设计。
