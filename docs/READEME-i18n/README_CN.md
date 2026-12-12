# 1flowbase

<p align="center">
  <img src="../../web/app/public/icon.svg" alt="1flowbase Logo" width="72" height="72">
</p>

<p align="center">
  <a href="../../README.md">English</a> | <b>简体中文</b>
</p>

**1flowbase** 是基于 Rust 和 PostgreSQL 的开源自托管 AI 网关与应用底座。把编程助手的会话保存在一起，统一接入多个模型，再把核对过的结论写进业务系统。

| 先解决一个问题 | 如何验证 |
| --- | --- |
| [备份 Claude Code 和 Codex 历史记录](https://1flowbase.taichuy.com/zh/docs/agent-logs-local/?utm_source=github&utm_medium=readme_cn&utm_content=history) | 保留当前模型配置，导入已有会话，在自己的 PostgreSQL 中找到来自两个客户端的记录。 |
| [让多个客户端共用一个 AI 网关](https://1flowbase.taichuy.com/zh/templates/ai-gateway-form-router/?utm_source=github&utm_medium=readme_cn&utm_content=gateway) | 填表发布模型，用 `/v1/models` 核对模型 ID，再从 Claude Code 或 Codex 发送一条测试请求。 |

**看一条可追溯的决定。** 打开[模拟工单 EXP-042](https://1flowbase.taichuy.com/zh/templates/cross-agent-memory-wiki/?utm_source=github&utm_medium=readme_cn&utm_content=decision)查看两条会话。导出 50,000 行时直接下载，50,001 行时返回后台任务编号。负责人确认规则后，将两条来源附到项目记录。

[快速开始](#快速开始) · [下载原生包](https://github.com/taichuy/1flowbase/releases/latest) · [隐私脱敏演示](https://1flowbase.taichuy.com/zh/?utm_source=github&utm_medium=readme_cn&utm_content=privacy_demo#privacy) · [接入 MCP](https://1flowbase.taichuy.com/zh/docs/quickstart-mcp/?utm_source=github&utm_medium=readme_cn&utm_content=mcp)

给仓库点个 Star，方便下次找到安装包和接入指南。

<p align="center">
  <a href="https://1flowbase.taichuy.com/zh/?utm_source=github&utm_medium=readme_cn"><b>官方网站</b></a> ·
  <a href="https://1flowbase.taichuy.com/zh/docs/?utm_source=github&utm_medium=readme_cn">在线文档</a> ·
  <a href="https://1flowbase.taichuy.com/zh/templates/?utm_source=github&utm_medium=readme_cn">场景模板</a> ·
  <a href="https://1flowbase.taichuy.com/zh/alternatives/?utm_source=github&utm_medium=readme_cn">选型对比</a> ·
  <a href="https://1flowbase.taichuy.com/zh/blog/?utm_source=github&utm_medium=readme_cn">工程博客</a> ·
  <a href="https://github.com/taichuy/1flowbase/releases/latest"><b>下载跨平台原生包</b></a>
</p>

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/stargazers"><img src="https://img.shields.io/github/stars/taichuy/1flowbase?style=social" alt="GitHub stars"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/github/license/taichuy/1flowbase" alt="License"></a>
  <img src="https://img.shields.io/badge/Rust-Native-ea580c" alt="Rust native packages">
  <img src="https://img.shields.io/badge/流式可逆-隐私脱敏-059669" alt="流式可逆隐私脱敏">
  <img src="https://img.shields.io/badge/OpenAI_%26_Claude-三协议网关-111827" alt="三协议网关">
  <img src="https://img.shields.io/badge/4元工具-渐进式_MCP-7c3aed" alt="渐进式 MCP">
  <img src="https://img.shields.io/badge/PostgreSQL-18_应用底座-0f766e" alt="PostgreSQL 应用底座">
  <img src="https://img.shields.io/badge/self--hosted-1flowbase-2563eb" alt="Self-hosted">
</p>

<p align="center">
  <strong>交流与社区：</strong>
  <a href="../assets/community/wechat.jpg" target="_blank">微信</a> |
  <a href="../assets/community/taichuy_doc_wechat_office.png" target="_blank">微信公众号（文档）</a> |
  <a href="https://x.com/Tacihu2021" target="_blank">Twitter</a>
</p>

<p align="center">
  <img src="../../docs/assets/why-1flowbase_cn.png" alt="1flowbase 功能与架构">
</p>



## 为编程助手设计的应用底座

用户在控制台操作业务数据，编程助手通过获准使用的 MCP 工具调用对应接口。应用可以按角色控制工具和数据的访问范围。

<p align="center">
  <img src="../../docs/assets/architecture_yewu_cn.png" alt="1flowbase 功能与架构">
</p>

## 技术架构

<p align="center">
  <img src="../../docs/assets/architecture_jishu_cn.png" alt="1flowbase 功能与架构">
</p>





**1flowbase 是一个可自托管的 AI Gateway 与 AI 应用运行时。**

从统一接入模型开始，在同一个运行时里沉淀会话数据，并继续构建 **Workflow、API、业务数据与 React 应用**。所有能力以 API 为基础，并可通过 MCP 交给 Agent 理解、构建和管理。

**分发智能，沉淀数据，构建应用。**

---

## 项目理念

- **会话记录**。在 PostgreSQL 中查看网关对话和采集器导入的本地会话。请按业务需要设置保留策略与访问权限，分别验证网关外发脱敏和本地记录。
- **一个“模型”可以是一条 Workflow**：高能力模型负责规划、判断与审计，低成本模型负责执行，组合后作为虚拟模型统一发布；模型本身也可以作为另一个模型的 Tool。
- **三种协议，一个入口**：支持 Anthropic Messages、OpenAI Chat Completions、OpenAI Responses 之间的转换，应用层不随供应商变化而改动。
- **为 Agent 而设计**：GUI 能做的运行时操作都建立在 API 之上，API 再通过 MCP 暴露给 Agent。MCP Gateway 采用 `list / get / call` 渐进式工具发现，避免把大量 Tool 一次性塞进上下文。
- **低代码效率 + 原生 React 自由度**：业务数据表可动态创建；UI 使用 React 代码区块编写，可直接使用整个 React 生态，而不是封闭的拖拽编辑器。

```text
Human → GUI ─┐
             ├→ API → AI Gateway / Workflow / Data / React UI → AI Application
Agent → MCP ─┘
```

---

## 快速开始

### Windows、macOS 和 Linux 原生包

从 [GitHub Releases](https://github.com/taichuy/1flowbase/releases/latest) 下载原生便携包。压缩包自带 Rust 服务、管理后台和 PostgreSQL 18，无需预装 Docker、Node.js 或数据库。

- **Windows (x64)**：`1flowbase-windows-x64.zip`
- **macOS (Apple Silicon / Intel)**：`1flowbase-macos-arm64.tar.gz` / `1flowbase-macos-x64.tar.gz`
- **Linux (x64 / arm64)**：`1flowbase-linux-x64.tar.gz` / `1flowbase-linux-arm64.tar.gz`

完整解压到可写目录，首次启动前在程序旁的 `.env` 设置自己的 `BOOTSTRAP_ROOT_PASSWORD`。Windows 双击 `1flowbase.exe`，macOS 和 Linux 以普通用户运行 `./start.sh`。默认地址为 `http://127.0.0.1:7800`。

按 Ctrl+C 停止服务，等待数据库退出。升级前单独备份 `.env` 和 `data/`。详见[原生版运行与升级说明](../../docker/native/README_CN.md)。

完整启动说明与阿里云镜像加速配置见 [快速安装与部署文档](https://1flowbase.taichuy.com/zh/docs/docker-aliyun-deploy/?utm_source=github&utm_medium=readme_cn)。

### 方式二：Docker 一键部署

需要 Docker 和 Docker Compose。建议先阅读 [Shell 脚本](../../scripts/shell/docker-deploy.sh)或 [PowerShell 脚本](../../scripts/powershell/docker-deploy.ps1)。Docker 默认地址为 `http://localhost:3100`。

**Linux / macOS**

```bash
curl -fsSL https://raw.githubusercontent.com/taichuy/1flowbase/main/scripts/shell/docker-deploy.sh | sh
```

**Windows PowerShell**

```powershell
irm https://raw.githubusercontent.com/taichuy/1flowbase/main/scripts/powershell/docker-deploy.ps1 | iex
```

**Windows CMD**

```cmd
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/taichuy/1flowbase/main/scripts/powershell/docker-deploy.ps1 | iex"
```

按提示完成配置即可启动。完整保存会话会产生较大数据量，高流量生产环境请提前评估存储容量、保留周期、备份与合规策略。

### Git 源码启动

**环境要求**

- Node.js `>=24.22.1`
- pnpm `12.21.0`（执行 `corepack enable` 和 `corepack install --global pnpm@12.21.0`）
- Rust stable 工具链（Cargo），版本 `1.99` 或更高
- Docker 与 Docker Compose（用于 PostgreSQL 等中间件）

**启动**

在仓库根目录执行：

```bash
git clone https://github.com/taichuy/1flowbase.git
cd 1flowbase
```

Linux 且有用户 systemd manager 时，首次源码构建前建议应用开发资源配置，
并把安装后的用户级包装器放到 PATH 前面：

```bash
bash scripts/shell/apply-resource-limits.sh
export PATH="$HOME/.local/bin:$PATH"
```

Rust 通常使用可用 CPU 和内存的一半，在容量允许时尽量满足 2 个逻辑 CPU、8 GiB
的构建预算。低配机器允许超过半机，内存仍保留系统和服务余量。这是预算目标，
不是已经验证的最低硬件要求；支持显式本地覆盖。Windows/macOS 使用同一 CPU 策略，
Linux systemd 内存配额不适用于这两个平台。详见[资源配置](../../scripts/README.md#dev-runtime)。

首次开发先预编译 Rust 测试目标，再启动服务：

```bash
node scripts/node/reset-rust-cache/cli.js --warmup-only
node scripts/node/dev-up.js
```

`--warmup-only` 先获取锁定依赖，再串行预编译构建和测试目标，保留已有缓存及运行中的服务，
不会执行测试。之后日常启动直接运行 `dev-up`，复用已有缓存即可。

`dev-up` 会启动 Docker 中间件、安装前端依赖、构建并运行后端，再启动前端。其他常用命令：

```bash
node scripts/node/dev-up.js status
node scripts/node/dev-up.js stop
node scripts/node/dev-up.js restart --frontend-only
node scripts/node/dev-up.js restart --backend-only
```

日志写入 `tmp/logs/`。更多常用脚本见 [scripts/README.md](../../scripts/README.md)。

---

## 与其他工具对比

| 当前任务 | 可以先评估 | 再看 1flowbase 的哪部分 |
| --- | --- | --- |
| 统一模型入口 | New API、Magpie、LiteLLM 或 OpenRouter 的渠道与协议 | [网关配置、对话留存和工作流发布](https://1flowbase.taichuy.com/zh/alternatives/new-api-sub2api-magpie/?utm_source=github&utm_medium=readme_cn) |
| 保存跨工具上下文 | Claude-Mem 的会话观察和 Mem0 的应用记忆 | [原始记录、人工确认的决定和权限](https://1flowbase.taichuy.com/zh/alternatives/claude-mem-mem0/?utm_source=github&utm_medium=readme_cn) |
| 知识检索与自动化 | Dify 的知识与工作流、n8n 的系统连接 | [在问答后维护业务记录](https://1flowbase.taichuy.com/zh/alternatives/dify/?utm_source=github&utm_medium=readme_cn) |
| 业务应用 | NocoBase 的应用开发，或用 Supabase 搭建数据后端 | [原生部署、动态建表与 React 区块](https://1flowbase.taichuy.com/zh/alternatives/nocobase/?utm_source=github&utm_medium=readme_cn) |

---

## Roadmap

- 开箱即用的应用模板（AI Gateway、多模型路由、企业 AI Gateway、AI 教育平台、Agent 应用后端）
- 优化官方 MCP Tool 描述，让 Codex 等 Coding Agent 无需阅读源码即可构建应用
- 完善 AI 会话数据的生命周期管理

---

## 使用教程、场景模板与选型对比

- [1flowbase 对比 New API、Sub2API 与 Magpie：会话记录、工作流和隐私脱敏](https://1flowbase.taichuy.com/zh/alternatives/new-api-sub2api-magpie/?utm_source=github&utm_medium=readme_cn)
- [1flowbase 对比 NocoBase：Rust 跨平台原生包与 AI 应用底座](https://1flowbase.taichuy.com/zh/alternatives/nocobase/?utm_source=github&utm_medium=readme_cn)
- [企业大模型隐私脱敏合规网关方案（SSE 流式还原与审计边界）](https://1flowbase.taichuy.com/zh/templates/enterprise-ai-privacy-gateway/?utm_source=github&utm_medium=readme_cn)
- [一套开源网关管齐 Claude Code、OpenClaw 与 Codex：三级轨迹、Token 账单与渐进式 MCP](https://1flowbase.taichuy.com/zh/blog/claude-code-openclaw-codex-ai-gateway-logs-mcp/?utm_source=github&utm_medium=readme_cn)
- [跨 Agent 日志汇总与结构化 PostgreSQL 记忆库模板](https://1flowbase.taichuy.com/zh/templates/cross-agent-memory-wiki/?utm_source=github&utm_medium=readme_cn)
- [让 GLM-5.2 在 Claude Code 里看图](https://1flowbase.taichuy.com/zh/docs/glm-vision/?utm_source=github&utm_medium=readme_cn)
- [完整在线文档目录](https://1flowbase.taichuy.com/zh/docs/?utm_source=github&utm_medium=readme_cn) · [官网交互演示](https://1flowbase.taichuy.com/zh/?utm_source=github&utm_medium=readme_cn)

---

## 仓库目录布局

```text
web/          前端根目录，基于 pnpm + Turbo 运作
api/          Rust 后端 Workspace 工作区
api/apps/     后端服务入口
api/crates/   共享后端 Crate 包
api/plugins/  插件源码工作区、HostExtension 清单与模板
docker/       本地中间件编排与自托管服务栈
scripts/      仓库级开发、测试、验证与调试脚本
```

---

## 参与贡献

非常欢迎社区贡献。在提交 Pull Request 之前，请运行以下验证脚本：

```bash
node scripts/node/verify.js repo
```

项目开发指导准则：

- [AGENTS.md](../../AGENTS.md)
- [web/AGENTS.md](../../web/AGENTS.md)
- [api/AGENTS.md](../../api/AGENTS.md)

---

## 友情链接

- [Linux.do](https://linux.do/) - 学 AI，上 L 站。
- [Aionui](https://github.com/iOfficeAI/AionUi) - 手机远程控制 AI 干活。
- [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) - 专为 AI 智能体设计的 Office 套件。
- [deepseek-pp](https://github.com/zhu1090093659/deepseek-pp) - DeepSeek 网页对话浏览器扩展插件。
- [MuseAI](https://github.com/yejiming/MuseAI) - 本地 AI 伴侣、文字冒险与穿书互动应用。
- [FrontAgent](https://github.com/FrontAgent/FrontAgent) - 专为前端工程设计的 AI Agent 系统。
- [RedBox](https://github.com/Jamailar/RedBox) - 面向小红书创作者的本地化 AI 创作工作台。

---

## 协议

社区版按 [Apache-2.0](../../LICENSE) 开源，允许商用。除系统设置开放的配置项外，社区希望保留 1flowbase 标识和链接。这项请求独立于许可证条款。付费多租户和商业白标授权尚未推出。详见[许可说明](https://1flowbase.taichuy.com/zh/license/?utm_source=github&utm_medium=readme_cn)。

---

## 贡献者

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=taichuy/1flowbase&max=50" alt="Contributors" />
  </a>
</p>

---

## Star 增长历史

<a href="https://www.star-history.com/?type=date&repos=taichuy%2F1flowbase">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&theme=dark&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
 </picture>
</a>

---

<div align="center">

**如果你希望 Agent 跨 AI、MCP、应用后端与 React 界面搭建并运营自托管应用，欢迎给 1flowbase 点一个 Star。**

[报告 Bug](https://github.com/taichuy/1flowbase/issues) · [提出新需求](https://github.com/taichuy/1flowbase/issues)

</div>
