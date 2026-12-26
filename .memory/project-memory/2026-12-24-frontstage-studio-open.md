---
memory_type: project
topic: 前台区块编辑器冷加载
created_at: '2026-12-24 18'
updated_at: '2026-12-24 18'
decision_policy: verify_before_decision
scope: [frontstage, vite]
status: active
---
用户批准 Codex 在项目内优化 Vite 远程开发下打开区块代码的等待及交互，未设截止日期。不调 FRP/Nginx，不凭客户端硬件设并发限制，保留正式构建性能。优化方向是消除开发服务器合成的内联映射、并行读取源码、共享不可变声明资源、区块反馈移交给编辑器。证据目录 tmp/test-governance/studio-open/，后续请重新核对当前实现和测量环境。
