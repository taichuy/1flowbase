# QA Severity Rules

| 严重度 | 含义 | 默认处理 |
| --- | --- | --- |
| `Blocking` | 当前问题会阻塞继续推进、交付或合并 | 必须先修复 |
| `High` | 当前问题风险高，默认必须修复 | 必须修复 |
| `Medium` | 当前问题不是阻塞，但已足够影响质量和可信度 | 本次变更引入项默认应修复；既有存量在未专项授权或冻结收口期归 warning |
| `Low` | 当前问题影响较小，但仍是质量债务 | 本次变更顺手可消则修；既有存量或冻结收口期仅记录，不触发返工扩散 |

## Severity Hints

| 场景 | 建议严重度 |
| --- | --- |
| 主路径走不通、关键结果错误、核心状态不一致 | `Blocking` |
| 改共享组件导致其他消费者行为变化 | `High` |
| 前后端字段契约漂移，或为了展示文案新增未标记业务字段别名 | `High` |
| 旧字段兼容已标记 `@field-contract-compat`，且有废弃计划和测试 | `Low` warning |
| 局部交互错位、映射不一致、回归缺口明显 | `Medium` |
| 无消费者小导出、过期注释、低风险废弃分支或命名含糊但未影响主路径 | `Low` warning |
| 文案、边角一致性、小范围低风险瑕疵 | `Low` |

## Backend Severity Hints

| 后端场景 | 建议严重度 |
| --- | --- |
| 绕过 service 直接改关键状态、插件绕过宿主注册与授权自行挂载系统接口、`public / control / runtime` 混层 | `Blocking` |
| 公共 API 契约变化未回归、受管插件绕过宿主注册、执行或授权边界、repository 混业务规则、`Resource Action Kernel` 托管边界失效 | `High` |
| HostExtension 绕过 manifest contribution 直接扩系统接口、直接改 Core 真值表，或 RuntimeExtension / CapabilityPlugin 直接持有 Redis、NATS、RabbitMQ 等基础设施连接 | `High` |
| `storage/durable/postgres` 内的 `storage-durable-postgres` repository / mapper 拆分被打回混层实现、`storage-durable / storage-object` 边界被混用、mapper 藏业务规则、dynamic modeling 与 runtime data 被混成同一层 | `High` |
| `ApiSuccess` / `204` / 错误结构不一致、后端验证命令或验证脚本缺失、测试目录或命名不对齐 | `Medium` |
| 文档、命名、低风险一致性瑕疵，但未直接影响行为 | `Low` |

## Frontend Severity Hints

| 前端场景 | 建议严重度 |
| --- | --- |
| 主路径可用，但共享样式递归覆盖打坏原生组件布局或交互 | `High` |
| 共享壳层或第三方组件覆写未做其他消费者回归 | `High` |
| 导航文案、`route id`、`path`、选中态不一致，用户路径真相被写散 | `Medium` |
| UI 质量没有真实证据，只按代码主观判断通过 | `Medium` |
| 目录边界失焦、测试目录未对齐、文件职责持续膨胀 | `Medium` |
| 低风险视觉一致性瑕疵，但不影响主路径和原生组件行为 | `Low` |

## Maintainability Severity Hints

| 可维护性场景 | 建议严重度 |
| --- | --- |
| 空转抽象污染公共 API、状态入口、数据一致性、前后端契约、插件边界或核心写路径 | `High` |
| 局部 wrapper / helper / service 无真实职责，已经增加理解成本、测试成本、blast radius 或重复修改概率 | `Medium` |
| 无消费者的小导出、过期注释、低风险废弃分支、命名含糊但暂未影响主路径 | `Low` warning |
| 只有命名直觉、没有调用方 / 边界 / 运行路径 / 历史证据 | `未验证`，不下确定结论 |

## Reporting Rules

- 本次变更范围内的 `Medium` 及以上真实问题默认进入修复范围；发版冻结复查期仅 `Blocking/High` 真实契约/功能破坏与 CI 红灯阻断放行，非新增范围的历史存量保持 `warning / advisory`
- 严禁将仅靠人工 mock 宿主底层多重极端异常（无真实可达输入复现）构造的假想故障定为 `Blocking/High/Medium`，严禁借 QA 分级倒逼业务堆叠防御性 `try/catch` 或 `unwrap_or`
- `Low` 不等于可以忽略，只是优先级最低；不得在收尾期为清零存量 `Low` 引发跨模块连锁改动
- 严重度判断必须基于证据和影响，不要只看改动大小
- 证据不足时不要强行给高结论，应该明确写未验证限制
- maintainability warning 不是修改授权；删除、合并抽象、改公共接口或清理兼容层须在现有授权范围内；缺少授权时才请求用户同意
- 非空 warning 或 `warningFiles` 只代表需要维护者查看，不自动改变 gate status；只有显式 error/blocker、失败 component 或非零 exit code才阻断
