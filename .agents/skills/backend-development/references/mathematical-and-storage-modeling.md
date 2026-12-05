# Mathematical, Algorithmic And Storage Modeling

## Universal 4-Step Backend Framing

面对复杂状态流转、图编排、并发争用、流式分块或性能瓶颈时，严禁堆叠 `if-else` 补丁、魔数阈值或无职责 `Manager` 层，统一按以下四步收敛（与 [design-rules.md](../../_shared/design-rules.md) 同源）：

1. **提取状态空间与真不变量**：明确输入定义域 $X$、持久化/输出状态空间 $Y$，以及在重试、乱序、断连、并发下绝不可违反的不变量 $I(y)$（幂等性、单调性、无环性、原子守恒、代际隔离、零明文泄漏）。
2. **映射同构数学结构与成熟算法**：将业务问题还原为标准计算模型（见下表），直接复用经证明的算法与数据结构。
3. **奥卡姆剃刀与原生栈裁决**：优先用 **Rust 类型系统/标准库容器** 与 **PostgreSQL 原生约束/索引/原子语句** 直接表达不变量；原生能力已闭合时立即停止，不为套公式造冗余抽象，**未经用户明确授权绝不引入新第三方 crate**。
4. **极值与反例验证**：针对空集/`0`、有符号分页上界溢出、跨 chunk 边界切割、并发失效竞态与环路输入建立确定性单测或隔离 PG 回归。

## Backend Archetype-To-Mechanism Matrix

以下仓库实践仅作方法论映射示例，遇到新场景须从当前问题重新建模，不得生搬硬套：

| 后端问题原型 | 数学 / 算法模型 | Rust & PostgreSQL 原生落地机制（仓内参考） |
| --- | --- | --- |
| 生命周期、协议阶段与权限裁决 | 确定性有限状态机（FSM）、偏序格与单向吸收态 | 闭合 `enum` / Type-State 封装合法迁移；`Core deny` 为吸收态不可被扩展 veto 恢复为 allow（`interface-runtime`） |
| 工作流编译、容器嵌套与依赖分析 | 有向图 $G=(V,E)$、拓扑序、Tarjan SCC 强连通分量、单次调用邻接索引 | 单次请求内建立借用出边索引与游标 BFS/DFS（$O(V+E)$），不保留全图传递闭包、不跨请求持久化可变索引（[graph-cost-model](../../../../docs/architecture/orchestration/graph-cost-model.md)） |
| 流式协议跨块改写与脱敏还原 | 有序不相交区间集 + 二分查找 + 逐通道 LIFO 边界状态机 | 排序非重叠匹配区间防二次污染；按语义通道独立缓冲跨 chunk 截断的占位符，在块结束/流退出时精确冲刷并单次转义（[privacy-masking](../../../../docs/architecture/privacy-masking.md)） |
| 多回合上下文续接与完整性校验 | 密码学哈希链 / 紧凑前缀证明 + 流式两遍扫描 | 用定长 `v3` `(version, item_count, digest)` 证明替代全量历史展开与缓存；超大异常文本走背压字节流避免整包物化（[Responses 兼容](../../../../docs/architecture/ai-gateway/compatibility.md)） |
| 队列领取、多节点租约与缓存并发回填 | 原子状态跃迁 + 单调代际版本号（Generation Fencing） | Outbox 用单条 `UPDATE ... RETURNING` 锁定并返回最新投递行；冷缓存加载前快照 `(workspace_gen, global_gen)`，写锁下代际一致才允许发布（防失效竞态脏回填） |
| 层级目录、唯一活动项与大表分页 | 树路径代数、谓词唯一约束与有界整数算术 | PostgreSQL 原生 `ltree` + keyset 游标分页（[ordered-tree](../../../../docs/architecture/ordered-tree/README_CN.md)）；全局至多一个激活项用部分唯一索引 `UNIQUE ((TRUE)) WHERE is_active = TRUE`；偏移分页统一走 `domain::PageRequest` checked signed 算术 |

## Hot Ephemeral Cache Vs PostgreSQL Truth

```text
高频、小型、启动/转发必需、可从主库秒级重建（TTL ≈ 5m，绑代际失效）
   └─► crates/storage/ephemeral（如已发布 agent-flow 启动拓扑、静态文档编码字节片、shared_snapshot 采样值）

长期、低频、大体量业务上下文、审计轨迹、协议恢复材料与权限真值
   └─► PostgreSQL 主库（按主键 / 复合索引 / keyset 游标按需投影读取，禁整树常驻内存）
```

- **准入硬边界**：进入 `storage/ephemeral` 的数据必须同时满足**小体积、读多写少、丢失不影响持久正确性（可透明回源重建）、具备明确 TTL 或代际驱逐钩子**。严禁把会话全量历史、未落盘业务真值或跨代际可变对象塞入 `ephemeral`。
- **零猜测性容量硬限制**：不对客户端合法输入体积、NDJSON 消息长度或业务表物理字节数设置拍脑袋硬阈值（如写死 `2 MiB` 拒绝）；资源保护通过流式背压、窗口确认、分片/游标查询与宿主动态资源配额实现。
