# Verification, Hygiene Gates And Runtime Forensics

## Fast Static Gates (`Level 1` — Zero Rust Link Cost)

修改 Rust 源码、SQL migration、接口契约或权限注册后，优先运行秒级静态反馈（无需编译链接庞大测试二进制）：

```bash
node scripts/node/verify-repo.js level1
```

编码阶段直接规避以下自动化门禁拦截项，不在事后靠改 baseline 掩盖问题：

| 静态门禁 | 自动拦截的高频缺陷 | 编码期合规要求 |
| --- | --- | --- |
| `check-rust-backend` | 生产代码 `.unwrap()` / `panic!()` / `dbg!()` / `todo!()` / `unimplemented!()`；敏感字段直接 `Serialize`；日志打印敏感凭据；async 路径调用 `std::fs::*` / `thread::sleep` / `reqwest::blocking` | 用 `Result` 显式传递错误，DTO 显式裁剪敏感字段，阻塞 IO 移出请求 async 路径；确属启动/同步边界的合法特例须在 `baseline.json` 绑定精确源码片段 SHA256 锚点与理由 |
| `pagination-hygiene` | `total_count.unwrap_or(items.len())` 伪造总数；手写 `(page - 1) * page_size` 未检溢出；`COUNT(*) OVER()` 配合越界空 `OFFSET` 页丢失总数 | 统一调用 `domain::PageRequest` checked offset；`OFFSET` 查询若使用窗口计数，必须在 `rows.is_empty()` 分支独立回查 `SELECT COUNT(*)` |
| `schema-hygiene` | 新表缺主键、缺非空 owner 外键、缺 `scope_id` 时序查询索引；`registered_system_table` 被篡改物理列；单活动项唯一索引缺 `(TRUE) WHERE ...` 精确谓词 | 按表性质归入 `managed_table`、`registered_system_table` 或窄 `ownedTableContracts`，保证正式 migration 正例与受控负例闭合（详见 [schema-hygiene/README.md](../../../../scripts/node/schema-hygiene/README.md)） |
| `console-operation-registry-hygiene` | `/api/console/*` 路由漏注册、重复归属、违反 `1 operation ↔ 1 method + route` 或缺静态英文 `summary + description` | 在 canonical Rust 注册源同步维护 `feature_id`、route ownership 与 catalog 元数据 |
| `repo-hygiene` | 业务模块私自 `reqwest::Client::new()`；未经标记的字段兼容别名 | 外部 HTTP 统一走 Host Network Egress；确需短期字段兼容时标注 `@field-contract-compat` 与到期日 |

## Targeted Behavioral Verification & Dynamic Resource Budget

后端编译与测试严格遵循**单 worktree 单 Cargo 进程 + 动态机器预算**原则（目标索引见 [API 测试目标](../../../../api/apps/api-server/tests/README.md)）：

- **动态资源适配（禁写死机器参数）**：统一通过仓库包装脚本运行验证，由运行时资源模块与本地私有的 `.1flowbase.verify.local.json`（及 Linux 开发环境 `dev.slice` / `dev-rust.slice` 动态配额）按当前机器有效 CPU/内存自动决策并行度；**禁止在仓库规则、脚本调用或命令参数中写死固定的核数比例或内存 GiB 数值**。
- **先选 Cargo Target，再按名称过滤**：`--lib <filter>` 仍会编译整个库测试集；对 `api-server` 抽离的集成目标优先使用 `--workspace --test <target>` 复用 workspace 预热编译图（避免单包 `-p` 触发不同 feature 图重编依赖）：

```bash
# 复用 workspace 预热图运行指定集成目标与过滤项
node scripts/node/test-backend.js --workspace --test api_config --filter parse_bind_addr

# 定向运行拆分后的协议适配域或业务 crate 单元/模块测试
node scripts/node/test-backend.js --package api-public-gateway --lib --filter compat_sse
node scripts/node/test-backend.js --package control-plane --lib --filter <module_or_case>

# 跨层真实 Service + PostgreSQL 行为与依赖边界验证
node scripts/node/test-backend.js --package control-plane-postgres-tests --test dependency_boundaries
```

- **覆盖真值意识**：HTTP 层拆分为 `api-server` + `api-host-kernel` + 六个协议域后，单独运行 `--package api-server` **不覆盖**六个域 crate 的库内单测；任何测试命令若命中 `0` 条用例均不构成通过证据。
- **门禁分层**：日常开发只跑覆盖本次改动风险的 `level1` 与最小定向 target；全量 `level2`（PR 影响域切片）与 `level3`（全量回归 + 覆盖率分片归并）留给集成/验收或 GitHub Actions 执行，重输出统一落盘 `tmp/test-governance/`。

## Authenticated Runtime Forensics (`api-debug`)

需要对本地或开发环境的受保护 API 做真实运行态请求取证时，统一使用仓库内置 `api-debug` 工具（自动加载开发凭据、管理临时会话、在写请求注入 `x-csrf-token`，并对落盘产物脱敏敏感请求头）：

```bash
node scripts/node/api-debug/cli.js GET /api/console/settings/applications --expect-status 200
node scripts/node/api-debug/cli.js POST /api/console/... --body-file <payload.json> --expect-status 200
```

严禁编写临时脚本直接裸调 `/api/public/auth/sign-in` 或把认证 Cookie / Token 原文打印到终端与报告中。
