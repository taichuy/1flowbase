# 1flowbase

<p align="center">
  <img src="../../web/app/public/icon.svg" alt="1flowbase Logo" width="120" height="120">
</p>

<p align="center">
  <a href="../../README.md">English</a> | <b>简体中文</b>
</p>

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/stargazers"><img src="https://img.shields.io/github/stars/taichuy/1flowbase?style=social" alt="GitHub Stars"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/github/license/taichuy/1flowbase" alt="Apache-2.0 许可证"></a>
  <a href="https://github.com/taichuy/1flowbase/releases/latest"><img src="https://img.shields.io/badge/Rust-原生包-ea580c" alt="Rust 原生包"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/architecture/"><img src="https://img.shields.io/badge/PostgreSQL-18-0f766e" alt="PostgreSQL 18"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/docker-aliyun-deploy/"><img src="https://img.shields.io/badge/部署-自托管-2563eb" alt="自托管部署"></a>
  <br>
  <a href="https://1flowbase.taichuy.com/zh/templates/ai-gateway-form-router/"><img src="https://img.shields.io/badge/OpenAI_%26_Claude-网关-111827" alt="OpenAI 与 Claude 网关"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/quickstart-mcp/"><img src="https://img.shields.io/badge/MCP-渐进式工具发现-7c3aed" alt="MCP 渐进式工具发现"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/agent-logs-local/"><img src="https://img.shields.io/badge/Agent_Logs-会话归档-0369a1" alt="Agent Logs 会话归档"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/fusion-workflow/"><img src="https://img.shields.io/badge/Workflow-多模型编排-4338ca" alt="Workflow 多模型编排"></a>
  <a href="https://1flowbase.taichuy.com/zh/docs/privacy-masking/"><img src="https://img.shields.io/badge/流式可逆-隐私脱敏-059669" alt="流式可逆隐私脱敏"></a>
</p>

<p align="center">
  <strong>社区交流</strong> ·
  <a href="../assets/community/wechat.jpg">微信</a> ·
  <a href="../assets/community/taichuy_doc_wechat_office.png">微信公众号</a> ·
  <a href="https://x.com/Tacihu2021">X（Twitter）</a>
</p>

**搭一次业务应用，团队在页面上用，AI Agent 通过 MCP 用。**

1flowbase 是一个开源、可自托管的 AI 工作平台。你可以用 PostgreSQL 数据表、React 页面和工作流搭建内部工具，把选定的查询和操作开放给 Claude Code、Codex 等助手，再把它们的工作记录与实际业务结果放在一起复盘。

**[在线体验 1flowbase](https://1flowbase2demo.taichuy.com/)** · 使用 GitHub 登录，无需本地部署。

比如，搭一个网站增长看板。你在页面上看上周发布了什么，Codex 通过 MCP 查同一份记录和 Umami 流量。下一次让 Claude Code 改网站时，它能先查到哪些做法试过、结果怎样、还有哪些问题没解决。

**已经在用 Claude Code 或 Codex？** 可以先试其中一项。

- [AI Gateway](https://1flowbase.taichuy.com/zh/docs/smart-routing/?utm_source=github&utm_medium=readme_cn&utm_campaign=readme_intro&utm_content=ai_gateway)：用 Rust 编写的网关按任务选择模型。
- [MCP Gateway](https://1flowbase.taichuy.com/zh/docs/quickstart-mcp/?utm_source=github&utm_medium=readme_cn&utm_campaign=readme_intro&utm_content=mcp_gateway)：只把需要的工具开放给 Agent，比如查询上周的发布记录。
- [Agent Logs](https://1flowbase.taichuy.com/zh/docs/agent-logs-local/?utm_source=github&utm_medium=readme_cn&utm_campaign=readme_intro&utm_content=agent_logs)：保留现有网关，用本地采集器归档会话，回看 Agent 调用了哪些工具。

[下载原生包](https://github.com/taichuy/1flowbase/releases/latest) · [Docker 部署](https://1flowbase.taichuy.com/zh/docs/docker-aliyun-deploy/?utm_source=github&utm_medium=readme_cn) · [官网交互导图](https://1flowbase.taichuy.com/zh/?utm_source=github&utm_medium=readme_cn#why-loop) · [中文文档](https://1flowbase.taichuy.com/zh/docs/) · [官方插件源码](https://github.com/taichuy/1flowbase-official-plugins)

[![从业务目标和历史经验开始，Agent 执行任务，团队对照工作轨迹和业务指标，将复盘结论留给下一次任务](../assets/1flowbase-work-loop-zh.gif)](https://1flowbase.taichuy.com/zh/#why-loop)

## 我们怎么用 1flowbase 维护这个开源项目

### 从 GitHub 增长榜里找值得研究的项目

[在演示实例中查看 GitHub 日榜](https://1flowbase2demo.taichuy.com/)，比较不同项目今天新增的 Star 数。

GitHub Trending 每天都在变。想知道哪些工具连续几天上榜，得先把每天看到的结果留下来。每条记录存日期、仓库全名、排名和来源链接，同一仓库同一天只计一次。

我们把项目、每日榜单和观察记录存进 1flowbase 业务表，给 Agent 开放只读查询。整理这份 README 时，我们通过 1flowbase Gateway 查了历史数据。你也可以在自己的工作区搭一张类似的表，然后让 Agent 回答这样的问题：

> 查过去 30 天的 GitHub Trending 记录。找出多次上榜的 Agent 工具，列出日期、排名和原始链接，再读它们的 README，看看第一屏怎样解释产品用途。

榜单是我们自己采集的工作区数据。新安装的实例需要接入数据源或导入记录。你也可以用同样的结构跟踪竞品发布、客户反馈或工单。

<details>
<summary>查看这次查询的结果 · 25 个有记录的日期，103 个仓库</summary>

2026 年 11 月 18 日至 12 月 17 日，工作区共保存了 369 条 GitHub Trending 日榜观察。以下天数只统计有记录的日期，README 内容按调研时的版本概括。

| 项目 | 有记录的上榜天数 | 从 README 首屏能看懂什么 |
| --- | ---: | --- |
| [Context Mode](https://github.com/mksglu/context-mode) | 7 | 怎样减少工具输出占用的 Agent 上下文 |
| [LangBot](https://github.com/langbot-app/LangBot) | 4 | 怎样把 AI 助手接入团队正在用的聊天软件 |
| [Hindsight](https://github.com/hindsightai/hindsight) | 3 | 怎样让 Agent 从已有经历中学习 |

</details>

### 做 SEO 时，把发布记录和搜索结果放在一起

假设你改了安装指南的标题。一周后网站流量上升，值得把同样的写法推广到其他页面吗？

1. **先查历史。** 在业务表里用页面 URL 关联目标关键词、旧标题、发布时间和会话来源。让 Agent 先查上次改动及其依据。
2. **记录执行过程。** 用 [Agent Logs](https://1flowbase.taichuy.com/zh/docs/agent-logs-local/) 采集 Claude Code 或 Codex 的对话、工具调用和可用的 Token 数据。把实际发布版本补进记录。
3. **核对结果。** 从 Google Search Console 导出同一页面和查询词的展示、点击与点击率。用 [Umami 插件](https://github.com/taichuy/1flowbase-official-plugins/tree/main/runtime-extensions/%40taichuy/umami) 查看落地页访问、来源和已配置的下载事件。
4. **把结论留给下次。** 如果新增访客主要来自 GitHub，搜索点击没有改善，就把来源变化和待验证问题写进[团队知识库](https://1flowbase.taichuy.com/zh/templates/cross-agent-memory-wiki/)。下一次任务可以通过 MCP 查回这些依据。

Search Console 提供搜索表现，Umami 记录到站后的行为。两份数据需要按页面和时间对照。单凭流量变化无法判断某次改动的效果。[用两周样例数据算一遍点击率和到站后的操作](https://1flowbase.taichuy.com/zh/blog/measure-seo-changes-with-search-console-and-umami/?utm_source=github&utm_medium=readme_cn&utm_campaign=hands_on&utm_content=seo_review)。

## 同一条业务记录，三种使用方式

| 谁在操作 | 使用入口 | 以网站增长看板为例 |
| --- | --- | --- |
| 团队成员 | **GUI** · 数据表、表单与 React 页面 | 查看趋势，确认发布版本，填写复盘结论 |
| 现有程序 | **API** · 为业务表开启接口 | 定期写入榜单快照、指标和来源链接 |
| AI Agent | **MCP** · 挂载经授权的工具 | 查询历史，比较变化，起草下次修改建议 |

你可以先让 Agent 只读。需要它写入时，再开放指定操作并配置角色权限。反复执行的步骤可以编排成工作流，按时间、事件或接口请求触发。

[查看应用功能](https://1flowbase.taichuy.com/zh/features/) · [接入 MCP](https://1flowbase.taichuy.com/zh/docs/quickstart-mcp/) · [验证工具权限](https://1flowbase.taichuy.com/zh/docs/mcp-tool-checks/)

## 让 Agent 使用业务数据时，哪些内容会发给外部模型？

以客服工单为例。团队希望模型总结问题，同时让内部项目编号留在自己的系统里。

在扩展中心启用 [隐私脱敏插件](https://github.com/taichuy/1flowbase-official-plugins/tree/main/runtime-extensions/%40taichuy/privacy-masking)，把规则 `EXP-[0-9]{3}` 绑定到发送请求的工作流或模型供应商实例。用一条模拟工单检查三处内容。

| 位置 | 示例内容 |
| --- | --- |
| 用户发送 | 请查一下 `EXP-042` 的交付进度 |
| 受控测试上游应收到 | 请查一下 `{{PROJECT_k7df5q2m}}` 的交付进度 |
| 开启还原、模型原样返回占位符且映射有效时 | 客户端再次看到 `EXP-042` |

即使占位符被拆到不同的 SSE 分片里，插件也能拼接后再尝试还原。实际占位符随配置变化。先在受控上游核对请求正文，再检查客户端显示和审计记录。

> 规则只覆盖绑定路径和命中的字段。本地文件、历史记录和独立采集器上传的原始会话仍需单独管理。使用外部模型前请检查授权范围和日志保留策略。

[查看脱敏配置与测试](https://1flowbase.taichuy.com/zh/docs/privacy-masking/) · [查看网关实现](https://github.com/taichuy/1flowbase/blob/main/docs/architecture/privacy-masking.md)

## 也可以从一个独立功能开始

| 你想完成的工作 | 可以直接使用或参考的实现 |
| --- | --- |
| 统一模型入口 | [自托管 AI Gateway](https://1flowbase.taichuy.com/zh/templates/ai-gateway-form-router/) 支持 OpenAI Responses、Chat Completions 和 Anthropic Messages。用[智能路由](https://1flowbase.taichuy.com/zh/docs/smart-routing/)按任务选择模型。 |
| 让多个模型共同回答 | [Fusion 工作流](https://1flowbase.taichuy.com/zh/docs/fusion-workflow/)并行调用多个模型，汇总后发布成一个模型接口。 |
| 归档 Claude Code 和 Codex 历史 | 保留原模型供应商和网关，用[本地采集器](https://1flowbase.taichuy.com/zh/docs/agent-logs-local/?utm_source=github&utm_medium=readme_cn&utm_campaign=hands_on&utm_content=archive)各同步一条 `EXP-042` 测试会话。网关脱敏不会自动处理独立采集器上传的日志。[用量明细](https://1flowbase.taichuy.com/zh/docs/token-bom/)取决于客户端提供的数据。 |
| 把工作流接进微信 | [微信助手模板](https://1flowbase.taichuy.com/zh/templates/wechat-ai-assistant-event-cli/)演示如何接收截图并交给模型解释。 |

[跟着五个案例操作，逐项核对结果](https://1flowbase.taichuy.com/zh/use-cases/?utm_source=github&utm_medium=readme_cn&utm_campaign=hands_on&utm_content=examples)

## 在本机运行

1. 从 [GitHub Releases](https://github.com/taichuy/1flowbase/releases/latest) 下载对应系统的原生包，完整解压到可写目录。包含 Rust 服务、管理后台和 PostgreSQL 18。
2. 首次启动前，在 `.env` 中将 `BOOTSTRAP_ROOT_PASSWORD` 改为自己的强密码。
3. Windows 双击 `1flowbase.exe`。macOS 或 Linux 在解压目录运行 `./start.sh`。
4. 打开 <http://127.0.0.1:7800>，用 `root` 和设置的密码登录。使用 Docker Compose 时，请按[部署指南](https://1flowbase.taichuy.com/zh/docs/docker-aliyun-deploy/)操作，默认后台端口为 `3100`。

**第一次试用**，可以在工作区建一张「页面改动」表，填入一条测试记录，包含页面、改动、发布日期和待验证问题。开启查询 API，按 [MCP 指南](https://1flowbase.taichuy.com/zh/docs/quickstart-mcp/) 只挂载这张表的查询工具，连接 Claude Code 或 Codex，然后问：

> 查询「页面改动」表。上次改了哪个页面？还有什么没验证？请引用原始记录，不要修改数据。

把回答和页面上的记录对照。两边能读到同一条数据后，再接入真实业务。

## 继续阅读与参与

准备自己搭建类似系统？可以从 [Rust 与 PostgreSQL 架构](https://1flowbase.taichuy.com/zh/docs/architecture/)、[插件开发指南](https://1flowbase.taichuy.com/zh/docs/plugin-extensions/)和[官方插件仓库](https://github.com/taichuy/1flowbase-official-plugins)开始。欢迎 Star 收藏，或在 [Issues](https://github.com/taichuy/1flowbase/issues) 分享你希望 Agent 接入的业务场景。

[贡献指南](https://github.com/taichuy/1flowbase/blob/main/CONTRIBUTING.md) · [Apache License 2.0](https://github.com/taichuy/1flowbase/blob/main/LICENSE)

## 致谢与友情链接

- [Linux.do](https://linux.do/) - 学 AI，上 L 站。
- [OpenAI](https://openai.com/form/codex-for-oss/) - 感谢早期 OpenAI 开发者计划对本项目的支持。
- [AionUi](https://github.com/iOfficeAI/AionUi) - 手机远程控制 AI 干活。
- [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) - 专为 AI 智能体设计的 Office 套件。
- [deepseek-pp](https://github.com/zhu1090093659/deepseek-pp) - DeepSeek 网页对话浏览器扩展插件。
- [MuseAI](https://github.com/yejiming/MuseAI) - 本地 AI 伴侣、文字冒险与穿书互动应用。
- [FrontAgent](https://github.com/FrontAgent/FrontAgent) - 专为前端工程设计的 AI Agent 系统。
- [Beav（原 RedBox）](https://github.com/Jamailar/Beav) - 面向小红书创作者的本地化 AI 创作工作台。

## 贡献者

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=taichuy/1flowbase&max=50" alt="Contributors" />
  </a>
</p>

## Star 增长历史

<a href="https://www.star-history.com/?type=date&repos=taichuy%2F1flowbase">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left" />
 </picture>
</a>
