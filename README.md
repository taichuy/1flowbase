# 1flowbase

<p align="center">
  <img src="web/app/public/icon.svg" alt="1flowbase logo" width="120" height="120">
</p>

<p align="center">
  <b>English</b> | <a href="docs/READEME-i18n/README_CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/taichuy/1flowbase"><img src="https://img.shields.io/github/stars/taichuy/1flowbase?style=social" alt="GitHub Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/taichuy/1flowbase" alt="Apache-2.0 license"></a>
  <a href="https://github.com/taichuy/1flowbase/releases/latest"><img src="https://img.shields.io/badge/Rust-Native-ea580c" alt="Native Rust package"></a>
  <a href="https://1flowbase.taichuy.com/docs/architecture/"><img src="https://img.shields.io/badge/PostgreSQL-18-0f766e" alt="PostgreSQL 18"></a>
  <a href="https://1flowbase.taichuy.com/docs/docker-aliyun-deploy/"><img src="https://img.shields.io/badge/Deploy-Self--hosted-2563eb" alt="Self-hosted deployment"></a>
  <br>
  <a href="https://1flowbase.taichuy.com/templates/ai-gateway-form-router/"><img src="https://img.shields.io/badge/OpenAI_%26_Claude-Gateway-111827" alt="OpenAI and Claude gateway"></a>
  <a href="https://1flowbase.taichuy.com/docs/quickstart-mcp/"><img src="https://img.shields.io/badge/MCP-Progressive_Discovery-7c3aed" alt="Progressive MCP tool discovery"></a>
  <a href="https://1flowbase.taichuy.com/docs/agent-logs-local/"><img src="https://img.shields.io/badge/Agent_Logs-Archive-0369a1" alt="Agent Logs session archive"></a>
  <a href="https://1flowbase.taichuy.com/docs/fusion-workflow/"><img src="https://img.shields.io/badge/Workflow-Multi--model-4338ca" alt="Multi-model workflow"></a>
  <a href="https://1flowbase.taichuy.com/docs/privacy-masking/"><img src="https://img.shields.io/badge/Streaming-PII_Masking-059669" alt="Reversible streaming PII masking"></a>
</p>

<p align="center">
  <strong>Community</strong> ·
  <a href="docs/assets/community/wechat.jpg">WeChat</a> ·
  <a href="docs/assets/community/taichuy_doc_wechat_office.png">WeChat Official Account</a> ·
  <a href="https://x.com/Tacihu2021">X (Twitter)</a>
</p>

**Build one app. Your team uses the UI. Your AI agents use MCP.**

1flowbase is an open-source, self-hosted platform for building internal tools that people and AI agents can use together. Build with PostgreSQL tables, React pages, and workflows. Choose which queries and actions to share with Claude Code, Codex, and other agents, then compare what they did with the results you care about.

**[Try the live demo](https://1flowbase2demo.taichuy.com/)** · Sign in with GitHub. No local setup required.

Take a website growth dashboard. You can review last week’s releases in the UI while Codex queries the same records and checks traffic in Umami through MCP. The next time you ask Claude Code to update the site, it can look up what you tried, what happened, and which questions are still open.

**Already using Claude Code or Codex?** Start with one feature.

- The Rust-based [AI Gateway](https://1flowbase.taichuy.com/docs/smart-routing/?utm_source=github&utm_medium=readme&utm_campaign=readme_intro&utm_content=ai_gateway) routes requests to different models by task.
- [MCP Gateway](https://1flowbase.taichuy.com/docs/quickstart-mcp/?utm_source=github&utm_medium=readme&utm_campaign=readme_intro&utm_content=mcp_gateway) lets you expose selected tools, such as a query for last week’s releases.
- [Agent Logs](https://1flowbase.taichuy.com/docs/agent-logs-local/?utm_source=github&utm_medium=readme&utm_campaign=readme_intro&utm_content=agent_logs) lets you keep your current gateway and use a local collector to review sessions and tool calls.

[Download a native package](https://github.com/taichuy/1flowbase/releases/latest) · [Deploy with Docker](https://1flowbase.taichuy.com/docs/docker-aliyun-deploy/?utm_source=github&utm_medium=readme) · [Interactive diagram](https://1flowbase.taichuy.com/?utm_source=github&utm_medium=readme#why-loop) · [Documentation](https://1flowbase.taichuy.com/docs/) · [Official plugins](https://github.com/taichuy/1flowbase-official-plugins)

[![An agent works toward a goal. The team compares its activity with business metrics and saves the findings for the next task.](docs/assets/1flowbase-work-loop-en.gif)](https://1flowbase.taichuy.com/#why-loop)

## How we use 1flowbase to maintain this project

### Find projects worth studying on GitHub Trending

[Explore the daily GitHub rankings in the demo](https://1flowbase2demo.taichuy.com/). Compare today’s star gains across projects.

GitHub Trending changes every day. To see which tools keep showing up, we save daily snapshots. Record the date, owner/repository, rank and source URL. Count each repository once per day.

We store repositories, rankings, and observations in 1flowbase tables and give agents read-only access. While writing this README, we queried those records through 1flowbase Gateway. With a similar table in your workspace, you can ask an agent:

> Check the last 30 days of GitHub Trending records. Find agent tools that appeared more than once. List the dates, ranks, and source links. Then read each README and explain how the opening tells readers what the project does.

We collected this data in our own workspace. On a fresh installation, connect a data source or import your own records. The same approach works for tracking competitor releases, customer feedback, or support tickets.

<details>
<summary>See our results across 25 days of data and 103 repositories</summary>

From November 18 through December 17, 2026, we recorded 369 entries from GitHub’s daily Trending list. Counts below cover only dates with saved snapshots. The summaries reflect the READMEs we reviewed at the time.

| Project | Days observed on the list | What the opening explains |
| --- | ---: | --- |
| [Context Mode](https://github.com/mksglu/context-mode) | 7 | How to keep tool output from filling an agent’s context window |
| [LangBot](https://github.com/langbot-app/LangBot) | 4 | How to bring AI assistants into the chat apps your team already uses |
| [Hindsight](https://github.com/hindsightai/hindsight) | 3 | How agents can learn from past experience |

</details>

### Review SEO changes alongside search performance

Suppose you rewrite the title of your installation guide. A week later, traffic is up. Should you use the same approach on other pages?

1. **Check the history.** Use the page URL to link the target query, previous title, publication date, and source conversation in a table. Ask the agent what changed last time and why.
2. **Record the work.** Use [Agent Logs](https://1flowbase.taichuy.com/docs/agent-logs-local/) to capture conversations, tool calls, and available token usage from Claude Code or Codex. Add the version that actually went live.
3. **Check the results.** Export impressions, clicks, and click-through rate for the same page and query from Google Search Console. Use the [Umami plugin](https://github.com/taichuy/1flowbase-official-plugins/tree/main/runtime-extensions/%40taichuy/umami) to check landing page visits, referrers, and any download events you’ve configured.
4. **Save what you learned.** If most new visitors came from GitHub and search clicks stayed flat, record that finding and any open questions in a [shared knowledge base](https://1flowbase.taichuy.com/templates/cross-agent-memory-wiki/). The next agent can retrieve the evidence through MCP.

Search Console measures search performance. Umami tracks what visitors do on your site. Compare the same pages and dates across both sources. A traffic increase alone can’t tell you whether the new title worked. [Check the math with two weeks of sample data](https://1flowbase.taichuy.com/blog/measure-seo-changes-with-search-console-and-umami/?utm_source=github&utm_medium=readme&utm_campaign=hands_on&utm_content=seo_review).

## One record, three ways to use it

| Who | How they connect | What they do on the growth dashboard |
| --- | --- | --- |
| Team members | **GUI** with tables, forms, and React pages | Review trends, confirm the live version, and record findings |
| Existing software | **API** enabled for a table | Write regular snapshots, metrics, and source links |
| AI agents | **MCP** with authorized tools | Query past work, compare changes, and suggest the next edit |

Start with read-only access. When an agent needs to write data, expose the specific actions it needs and grant the appropriate role permissions. Turn recurring steps into workflows triggered by schedules, events, or API requests.

[Explore features](https://1flowbase.taichuy.com/features/) · [Connect via MCP](https://1flowbase.taichuy.com/docs/quickstart-mcp/) · [Verify tool permissions](https://1flowbase.taichuy.com/docs/mcp-tool-checks/)

## What does an external model see?

Suppose your support team wants a model to summarize tickets while keeping internal project IDs private.

Enable the [privacy masking plugin](https://github.com/taichuy/1flowbase-official-plugins/tree/main/runtime-extensions/%40taichuy/privacy-masking) in the extension center. Bind the rule `EXP-[0-9]{3}` to the workflow or model provider instance that sends the request. Use a sample ticket to check what appears at each step.

| Step | Example |
| --- | --- |
| User sends | Check the delivery status of `EXP-042`. |
| A test endpoint you control should receive | Check the delivery status of `{{PROJECT_k7df5q2m}}`. |
| Client receives the reply | The client sees `EXP-042` again if restoration is enabled, the model returns the placeholder unchanged, and the mapping is still valid. |

The plugin can reassemble a placeholder split across server-sent event (SSE) chunks before attempting to restore it. The exact placeholder depends on your configuration. Verify the request body at your test endpoint first, then check the client and audit logs.

> Masking applies only to matching fields on routes covered by the policy. Manage local files, historical records, and raw sessions uploaded by independent collectors separately. Review access permissions and log retention before using external models.

[Configure and test masking](https://1flowbase.taichuy.com/docs/privacy-masking/) · [Explore the gateway implementation](docs/architecture/privacy-masking.md)

## Start with a single feature

| What you want to do | Where to start |
| --- | --- |
| Use one endpoint for multiple models | The [self-hosted AI gateway](https://1flowbase.taichuy.com/templates/ai-gateway-form-router/) supports OpenAI Responses, Chat Completions, and Anthropic Messages. Use [smart routing](https://1flowbase.taichuy.com/docs/smart-routing/) to select a model by task. |
| Combine answers from several models | A [Fusion workflow](https://1flowbase.taichuy.com/docs/fusion-workflow/) runs models in parallel, combines their answers, and exposes the workflow as a single model endpoint. |
| Archive Claude Code and Codex history | Keep your model provider and gateway. Use the [local collectors](https://1flowbase.taichuy.com/docs/agent-logs-local/?utm_source=github&utm_medium=readme&utm_campaign=hands_on&utm_content=archive) to sync one `EXP-042` test session per client. Gateway masking does not automatically cover collector uploads. [Token counts](https://1flowbase.taichuy.com/docs/token-bom/) depend on what each client reports. |
| Connect a workflow to WeChat | The [WeChat assistant template](https://1flowbase.taichuy.com/templates/wechat-ai-assistant-event-cli/) shows how to receive a screenshot and ask a model to explain it. |

[Try five hands-on examples and check your results](https://1flowbase.taichuy.com/use-cases/?utm_source=github&utm_medium=readme&utm_campaign=hands_on&utm_content=examples)

## Run locally

1. Download the native package for your platform from [GitHub Releases](https://github.com/taichuy/1flowbase/releases/latest). Extract the entire archive to a writable directory. It includes the Rust service, admin console, and PostgreSQL 18.
2. Before the first launch, set `BOOTSTRAP_ROOT_PASSWORD` in `.env` to a strong password.
3. On Windows, double-click `1flowbase.exe`. On macOS or Linux, run `./start.sh` from the extracted directory.
4. Open <http://127.0.0.1:7800> and sign in as `root` with the password you set. If you use Docker Compose, follow the [deployment guide](https://1flowbase.taichuy.com/docs/docker-aliyun-deploy/). The console defaults to port `3100` for Docker.

**Try a read-only query.** Create a table called `Page changes` in your workspace. Add one test record with the page URL, what changed, the publication date, and an open question. Enable the query API and follow the [MCP guide](https://1flowbase.taichuy.com/docs/quickstart-mcp/) to expose only the table’s query tool. Connect Claude Code or Codex and ask:

> Check the Page changes table. Which page did we update most recently? What do we still need to verify? Cite the original record and leave the data unchanged.

Compare the answer with the record in the UI. Once both show the same data, try connecting a real data source.

## Learn more and contribute

Building a similar system? Explore the [Rust and PostgreSQL architecture](https://1flowbase.taichuy.com/docs/architecture/), [plugin development guide](https://1flowbase.taichuy.com/docs/plugin-extensions/), and [official plugin repository](https://github.com/taichuy/1flowbase-official-plugins). Star this repository to find it again, or [open an issue](https://github.com/taichuy/1flowbase/issues) to share a workflow you’d like your agents to use.

[Contributing](CONTRIBUTING.md) · [Apache License 2.0](LICENSE)

## Thanks and friends

- [Linux.do](https://linux.do/) - Learn AI, on L Station.
- [OpenAI](https://openai.com/form/codex-for-oss/) - Thanks to the early OpenAI Developer Program for supporting this project.
- [AionUi](https://github.com/iOfficeAI/AionUi) - Remotely control AI from your phone.
- [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) - Office suite designed for AI Agents.
- [deepseek-pp](https://github.com/zhu1090093659/deepseek-pp) - DeepSeek web chat browser extension.
- [MuseAI](https://github.com/yejiming/MuseAI) - Local AI companion, text adventure, and interactive fiction app.
- [FrontAgent](https://github.com/FrontAgent/FrontAgent) - AI Agent system designed for frontend engineering.
- [Beav (formerly RedBox)](https://github.com/Jamailar/Beav) - Localized AI creation workspace for Xiaohongshu creators.

## Contributors

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=taichuy/1flowbase&max=50" alt="Contributors" />
  </a>
</p>

## Star History

<a href="https://www.star-history.com/?type=date&repos=taichuy%2F1flowbase">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left" />
 </picture>
</a>
