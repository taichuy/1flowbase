# Rust Backend Quality Gates

## Purpose

当评估范围深入 Rust 类型安全、并发锁、事务一致性、过度防御坏味道或 `check-rust-backend` 静态审查基线时，用本卡补充 [backend-regression-steps.md](backend-regression-steps.md)。Rust 编码规范真值见 `backend-development` 的 [rust-backend-practices](../../../backend-development/references/rust-backend-practices.md)，此处只列 **QA 验收核查点与静态门禁判读规则**。

## QA Invariant & Smell Verification

验收时必须能由源码、测试收据或数据库约束给出确定性回答（缺证据标 `未验证`）：

1. **非法状态与越界写是否物理阻断**：核心概念是否用 newtype / 闭合 `enum` 封装且状态字段私有；是否存在 handler 或 repository 绕过领域方法/service command 直接改状态。
2. **错误保真与反过度防御**：是否存在 `.ok()` / `unwrap_or_default()` 吞掉 DB/权限/外部失败，是否存在层层重复判空、无职责 `Manager/Wrapper`、伪造分页总数或为迁就旧失效测试保留的生产兼容死分支。
3. **事务、幂等与并发安全**：多状态写入是否在同一短事务内且事务中零外部慢 IO；重放/撤权/切版竞态是否有幂等键、唯一/部分唯一约束、`UPDATE ... RETURNING` 或代际版本号（generation fencing）兜底；async 路径是否零同步阻塞、锁是否零跨 `.await` 持有。
4. **安全作用域与脱敏**：`ActorContext / tenant_id / scope_id` 是否显式传递；响应 DTO 与结构化 `tracing` 是否彻底隔离密码、token、Cookie、连接密文与隐私原文。

## Static Gate & SHA256 Baseline Auditing (`check-rust-backend`)

- **门禁吸收关系**：`test-backend.js` 与 `verify-backend.js all/static` 均会自动执行 `check-rust-backend`（输出 `tmp/test-governance/rust-backend-static-gate.json`）；同一候选代码与扫描器未变时直接复用报告，不随每次子测试重复扫描。
- **硬阻断与审查边界**：
  - 未被有效 baseline 覆盖的生产路径 `unwrap` / `panic!` / `dbg!` / `todo!` / `unimplemented!`、`no-sensitive-serialize`（注意：条件性 `skip_serializing_if` 不能证明凭据永不输出，仅无条件 `serde(skip / skip_serializing)` 合法）与 `no-sensitive-logging` 均为 `error` 阻断。
  - `any(test, feature = "prod")` 可能进入生产构建，不属于纯 `#[cfg(test)]` 豁免。
  - `scripts/node/check-rust-backend/baseline.json` 仅认可绑定精确源码锚点完整 SHA256 与具体理由的历史受审项（历史行号不构成证据）；**本次新引入的违规必须直接修代码，严禁顺手塞进 `baseline.json` 蒙混过关**。
- **重型门禁归属**：workspace 级 `cargo clippy --workspace --all-targets`、`cargo test --workspace` 与供应链变动时的 `cargo deny check` 按阶段交由 CI / Stage 2 分片或用户显式指令执行，不作为本地 Stage 1 默认必跑项。
