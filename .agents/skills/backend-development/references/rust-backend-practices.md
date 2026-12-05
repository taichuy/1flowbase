# Rust Backend Practices

## Principle

类型表达不变量，边界一次校验，错误显式分层传播，状态机封装合法转换，副作用收敛在端口边界，异步路径零隐式阻塞，生产代码零未受审 `unwrap` / `panic!`。

## Core Rules

- **生产路径禁逃逸宏**：非测试生产代码禁止 `.unwrap()`、`panic!()`、`dbg!()`、`todo!()`、`unimplemented!()`（由 `check-rust-backend` 静态门禁强拦）；启动期硬编码不变量若确需 `expect("明确原因")`，须满足静态门禁审查约束。
- **错误显式分层与上游保真**：区分领域/业务错误与系统基础设施错误；`sqlx::Error`、底层 IO 与 `anyhow::Error` 不直接裸露为 HTTP 契约。AI Gateway 等代理链路必须原样保留上游供应商状态码、错误对象与扩展字段，内部归档或 GC 失败不得覆盖上游报错。
- **Newtype 与私有状态**：关键身份与受限值使用领域 newtype，不在核心层裸传混用 `String` / `Uuid` / `i64`；聚合状态字段保持私有，只能经领域方法、service command 或 action 转换。
- **`Option` 与 `Result` 语义分离**：`Option` 仅表达业务上合法缺失，`Result` 表达失败；严禁用 `.ok()` 或 `unwrap_or_default()` 吞掉数据库、反序列化、权限或外部调用错误。
- **分层职责单一**：`crates/api/<domain>` 路由适配层只做协议解析、Binding 接入与响应投影；`control-plane` 编排权限、状态流转、事务、幂等与审计；`domain` 保证纯业务不变量；`storage` repository 只做持久化与 actor/scope 查询投影。
- **DTO / Domain / Row 显式映射**：不把含密钥、凭证哈希或内部标记的持久化结构直接 `#[derive(Serialize)]` 暴露到响应（`check-rust-backend` 的 `no-sensitive-serialize` 会直接阻断）。
- **事务短小且不跨外部慢调用**：单用例写多处持久状态时明确数据库事务边界；绝不在未提交的 PostgreSQL 事务内等待外部 HTTP、子进程 RPC 或对象存储慢 IO。
- **双层不变量保护**：关键业务约束同时由 Rust 类型/状态机与 PostgreSQL 唯一索引、外键、`CHECK` 约束兜底。
- **异步非阻塞与锁纪律**：async 请求链路禁止 `std::fs::*`、`std::thread::sleep`、`reqwest::blocking` 或高耗时同步计算（重计算放 `spawn_blocking` 或独立 worker，冷启动慢探测下放到启动/后台任务）；同步锁（`Mutex`/`RwLock`）内只做纳秒/微秒级内存读写，严禁跨 `.await` 持锁。
- **Host Network Egress 与配置集中注入**：出站 HTTP 统一向 Host Network Egress 申请受控 client，禁业务代码直接 `reqwest::Client::new()`；配置在启动期集中解析注入，运行热路径不散落读取环境变量。
- **结构化脱敏日志**：关键状态迁移与外部错误使用结构化 `tracing`；密码、Cookie、API Key、CSRF token、连接密文与隐私原文绝不进入日志（受 `no-sensitive-logging` 门禁约束）。

## Security And Scope

- 资源读写必须显式携带经认证密封的 `ActorContext` / `tenant_id` / `scope_id`（物理列统一为 `scope_id`，应用统一为 `application_id`，不用 `team_id/app_id` 别名）。
- 已认证 `root` 按系统超级管理员白名单规则处理，同时严格区分 `system`（`SYSTEM_SCOPE_ID`）与业务 `workspace` 命名面。
- 入口操作资格（console operation）、数据归属/行级可见性与插件贡献授权三者独立裁决，不互相替代或隐式推导。

## Anti-Over-Defensive Guardrails

AI（尤其长上下文多轮迭代时）极易写出破坏可读性与掩盖真错误的“过度防御代码”，实现与自审时严格执行以下剃刀规则：

- **边界校验一次，内部信任类型**：输入合法性在 API/协议/插件入口通过 `TryFrom` 或构造函数一次性收敛；进入 `control-plane` 与 `domain` 后直接消费已验证类型，不在内部三四层函数重复写相同的空字符串、范围或兜底分支。
- **禁止猜测性兜底与假正常值**：缺必需历史证明、缺有效授权、计数查询缺失或快照代际冲突时直接 fail closed 返回明确错误，严禁写 `unwrap_or(items.len())`、伪造空历史或静默回退到旧版本逻辑。
- **禁止无职责包装与猜测性限流**：不为“以后可能扩展”提前包一层无状态转换的 `Manager/Helper/Wrapper`，也不臆造 `MAX_ITEMS = 1000`、`MAX_PAYLOAD = 2MB` 等客户端业务容量硬限制。
- **不给失效旧测试写生产兼容分支**：新契约已获确认时直接更新过期测试与 fixture，绝不在生产代码保留无业务消费者的兼容死分支。

## Minimum Test Expectations

- **Domain unit test**：锁定状态机合法/非法迁移、边界极值与算术/区间不变量。
- **Service / Action test**：覆盖用例主路径、未授权拒绝（403/veto）、幂等重入与失败回滚。
- **Repository / PG integration test**：使用正式 migrations 与隔离 schema 验证 SQL、分页边界、唯一/部分唯一约束、外键及历史保留（如删用户后资源仍可读）。
- **API / Consumer contract test**：验证真实协议路由、状态码、DTO 原名序列化、敏感字段不泄漏及下游消费者（如 OpenAPI / MCP）契约闭合。

## Completion Self-Check

交付前逐项核对（做不到须写明原因与风险位置，不得冒充完成）：

1. 错误是否被 `Option` / `unwrap_or` 静默吞掉，或上游供应商报错被内部日志/归档失败覆盖？
2. 非法状态是否仍能绕过领域方法被外部 `pub` 字段直接构造？
3. 请求重放、并发竞争或插件停用/撤权瞬间，是否有幂等键、事务锁或 generation fencing 兜底？
4. 事务内是否混入了外部网络/子进程调用，async 路径是否有同步阻塞或跨 `.await` 持锁？
5. 响应 DTO 与 `tracing` 日志是否确保零敏感字段泄漏、零临时语义别名？
6. 分页、DDL 迁移与静态卫生门禁是否符合 [verification-and-hygiene-gates](verification-and-hygiene-gates.md)？
