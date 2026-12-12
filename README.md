# 1flowbase

<p align="center">
  <img src="web/app/public/icon.svg" alt="1flowbase Logo" width="72" height="72">
</p>

<p align="center">
  <b>English</b> | <a href="docs/READEME-i18n/README_CN.md">简体中文</a>
</p>

**1flowbase** is a self-hosted AI gateway and application platform built with Rust and PostgreSQL. Keep your coding sessions in one place, route models through a shared API and turn reviewed decisions into project records.

| Start with a task | What to check |
| --- | --- |
| [Back up Claude Code and Codex history](https://1flowbase.taichuy.com/docs/agent-logs-local/?utm_source=github&utm_medium=readme&utm_content=history) | Keep your current provider. Import existing transcripts and find a turn from each client in your own PostgreSQL database. |
| [Route models through one gateway](https://1flowbase.taichuy.com/templates/ai-gateway-form-router/?utm_source=github&utm_medium=readme&utm_content=gateway) | Publish a model from a form. Check its ID at `/v1/models`, then send a test request from Claude Code or Codex. |

**Try a sample decision.** [Open EXP-042](https://1flowbase.taichuy.com/templates/cross-agent-memory-wiki/?utm_source=github&utm_medium=readme&utm_content=decision) and check the two synthetic conversations. An export of 50,000 rows downloads immediately. An export of 50,001 rows returns a job ID. A reviewer confirms the rule and links both sources.

[Quick start](#quick-start) · [Native packages](https://github.com/taichuy/1flowbase/releases/latest) · [Privacy masking demo](https://1flowbase.taichuy.com/?utm_source=github&utm_medium=readme&utm_content=privacy_demo#privacy) · [MCP setup](https://1flowbase.taichuy.com/docs/quickstart-mcp/?utm_source=github&utm_medium=readme&utm_content=mcp)

Star this repository to find the packages and setup guides again.

<p align="center">
  <a href="https://1flowbase.taichuy.com/?utm_source=github&utm_medium=readme"><b>Official Website</b></a> ·
  <a href="https://1flowbase.taichuy.com/docs/?utm_source=github&utm_medium=readme">Documentation</a> ·
  <a href="https://1flowbase.taichuy.com/templates/?utm_source=github&utm_medium=readme">Templates</a> ·
  <a href="https://1flowbase.taichuy.com/alternatives/?utm_source=github&utm_medium=readme">Comparisons</a> ·
  <a href="https://1flowbase.taichuy.com/blog/?utm_source=github&utm_medium=readme">Engineering Blog</a> ·
  <a href="https://github.com/taichuy/1flowbase/releases/latest"><b>Download Native Packages</b></a>
</p>

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/stargazers"><img src="https://img.shields.io/github/stars/taichuy/1flowbase?style=social" alt="GitHub stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/taichuy/1flowbase" alt="License"></a>
  <img src="https://img.shields.io/badge/Rust-Native-ea580c" alt="Rust native packages">
  <img src="https://img.shields.io/badge/Streaming-PII_Masking-059669" alt="Streaming PII Masking">
  <img src="https://img.shields.io/badge/OpenAI_%26_Claude-Gateway-111827" alt="OpenAI and Claude Gateway">
  <img src="https://img.shields.io/badge/Progressive-MCP_Gateway-7c3aed" alt="Progressive MCP Gateway">
  <img src="https://img.shields.io/badge/PostgreSQL-18_App_Runtime-0f766e" alt="PostgreSQL App Runtime">
  <img src="https://img.shields.io/badge/self--hosted-1flowbase-2563eb" alt="Self-hosted">
</p>

<p align="center">
  <strong>Community:</strong>
  <a href="docs/assets/community/wechat.jpg" target="_blank">WeChat</a> |
  <a href="docs/assets/community/taichuy_doc_wechat_office.png" target="_blank">WeChat Official Account</a> |
  <a href="https://x.com/Tacihu2021" target="_blank">Twitter</a>
</p>

<p align="center">
  <img src="docs/assets/why-1flowbase_en.png" alt="Why 1flowbase">
</p>

## An Application Foundation Designed for Agents

People work in the console. Agents call authorized APIs through MCP. Configure the operations available to each client and verify access as the intended user.

<p align="center">
  <img src="docs/assets/architecture_yewu_en.png" alt="1flowbase Business Architecture">
</p>

## Technical Architecture

<p align="center">
  <img src="docs/assets/architecture_jishu_en.png" alt="1flowbase Technical Architecture">
</p>

**1flowbase is a self-hosted AI Gateway and AI application runtime.**

Start by unifying model access, retain conversation data in the same runtime, and keep building **Workflows, APIs, business data, and React applications** on top of it. Every capability is API-based and can be exposed to Agents through MCP to understand, build, and manage.

**Dispatch intelligence, retain data, build applications.**

---

## Philosophy

- **Conversation history.** Review gateway conversations and supported local sessions in PostgreSQL. Retention and access require explicit decisions. Configure privacy masking separately for outbound requests and check what is saved locally.
- **A "model" can be a Workflow**: High-capability models plan, judge, and audit; low-cost models execute. The combination is published as a single virtual model, and a model can itself be used as a Tool by another model.
- **Three protocols, one entry point**: Conversion between Anthropic Messages, OpenAI Chat Completions, and OpenAI Responses, so your application layer doesn't change when providers do.
- **Designed for Agents**: Every runtime operation available in the GUI is built on APIs, which are exposed to Agents via MCP. The MCP Gateway uses progressive `list / get / call` tool discovery instead of stuffing every Tool into the context at once.
- **Low-code efficiency + native React freedom**: Business tables can be created dynamically; UIs are written as React code blocks with access to the entire React ecosystem, not a closed drag-and-drop editor.

```text
Human → GUI ─┐
             ├→ API → AI Gateway / Workflow / Data / React UI → AI Application
Agent → MCP ─┘
```

---

## Quick Start

### Native packages for Windows, macOS and Linux

The [native archives](https://github.com/taichuy/1flowbase/releases/latest) include the Rust service, web console and PostgreSQL 18. No Docker, Node.js or separate database installation is required.

- **Windows (x64)**: `1flowbase-windows-x64.zip`
- **macOS (Apple Silicon / Intel)**: `1flowbase-macos-arm64.tar.gz` / `1flowbase-macos-x64.tar.gz`
- **Linux (x64 / arm64)**: `1flowbase-linux-x64.tar.gz` / `1flowbase-linux-arm64.tar.gz`

Extract the whole archive into a writable directory. Set your own `BOOTSTRAP_ROOT_PASSWORD` in the adjacent `.env` before first launch. Open `1flowbase.exe` on Windows or run `./start.sh` as a regular user on macOS or Linux. The console opens at `http://127.0.0.1:7800`.

Stop with Ctrl+C and wait for PostgreSQL to exit. Back up `.env` and `data/` separately before upgrading. See the [native upgrade guide](docker/native/README.md).

See the [Quick Install & Deployment Guide](https://1flowbase.taichuy.com/docs/docker-aliyun-deploy/?utm_source=github&utm_medium=readme) for native startup and Docker configuration.

### Option 2: 1-Line Docker Deploy

Install Docker and Compose first. Review the [shell script](scripts/shell/docker-deploy.sh) or [PowerShell script](scripts/powershell/docker-deploy.ps1) before running it. Docker defaults to `http://localhost:3100`.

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

Follow the prompts to finish configuration and start 1flowbase. Storing full conversations can generate large data volumes; for high-traffic production, plan storage capacity, retention, backup, and compliance in advance.

### Git

**Requirements**

- Node.js `>=24.22.1`
- pnpm `12.21.0` (run `corepack enable` and `corepack install --global pnpm@12.21.0`)
- Rust stable toolchain (Cargo), version `1.99` or newer
- Docker with Docker Compose (for middleware such as PostgreSQL)

**Start**

Run from the repository root:

```bash
git clone https://github.com/taichuy/1flowbase.git
cd 1flowbase
```

Before the first source build on Linux with a user systemd manager, apply the
development resource profile and put its user-level wrappers on PATH:

```bash
bash scripts/shell/apply-resource-limits.sh
export PATH="$HOME/.local/bin:$PATH"
```

Rust normally uses half the available CPU and memory, targeting at least 2 logical
CPUs and 8 GiB when capacity permits. Smaller machines may exceed the half-machine
share; memory still leaves OS/service headroom. These are build budget targets,
not verified minimum hardware requirements. Explicit local settings remain supported.
Windows/macOS use the same CPU policy; Linux systemd memory limits do not apply there.
See [resource configuration](scripts/README.md#dev-runtime) for limits and overrides.

For first-time development, precompile the Rust test targets, then start the services:

```bash
node scripts/node/reset-rust-cache/cli.js --warmup-only
node scripts/node/dev-up.js
```

`--warmup-only` fetches locked dependencies and compiles build/test targets in sequence
without deleting existing caches or stopping services; it does not execute tests.
For subsequent daily starts, run `dev-up` directly to reuse the caches.

`dev-up` starts the Docker middleware, installs frontend dependencies, builds and runs the backend, and starts the frontend. Other common commands:

```bash
node scripts/node/dev-up.js status
node scripts/node/dev-up.js stop
node scripts/node/dev-up.js restart --frontend-only
node scripts/node/dev-up.js restart --backend-only
```

Logs are written to `tmp/logs/`. For more scripts, see [scripts/README.md](scripts/README.md).

---

## Comparison

| Your task | Also evaluate | What to test in 1flowbase |
| --- | --- | --- |
| Model routing | LiteLLM for a proxy, SDK and MCP gateway, or OpenRouter for hosted model access | [Model routing, privacy rules and editable records](https://1flowbase.taichuy.com/alternatives/litellm-security-alternative/?utm_source=github&utm_medium=readme) |
| Agent memory | Claude-Mem for session observations or Mem0 for application memory | [Source sessions, reviewed decisions and permissions](https://1flowbase.taichuy.com/alternatives/claude-mem-mem0/?utm_source=github&utm_medium=readme) |
| Knowledge and automation | Dify for knowledge workflows or n8n for integrations | [Publish a multi-model workflow as one endpoint](https://1flowbase.taichuy.com/docs/fusion-workflow/?utm_source=github&utm_medium=readme) |
| Internal applications | NocoBase and Retool for applications, Supabase for a data backend | [Native setup, dynamic tables and React blocks](https://1flowbase.taichuy.com/alternatives/nocobase-retool/?utm_source=github&utm_medium=readme) |

---

## Roadmap

- Out-of-the-box application templates (AI Gateway, multi-model router, enterprise AI Gateway, AI education platform, Agent application backend)
- Better official MCP Tool descriptions so Coding Agents like Codex can build applications without reading the source code
- Lifecycle management for AI conversation data

---

## Tutorials, Templates & Comparisons

- [1flowbase vs LiteLLM: Self-Hosted AI Gateways](https://1flowbase.taichuy.com/alternatives/litellm-security-alternative/?utm_source=github&utm_medium=readme)
- [1flowbase vs NocoBase / Retool: Rust + PostgreSQL Applications](https://1flowbase.taichuy.com/alternatives/nocobase-retool/?utm_source=github&utm_medium=readme)
- [Self-Hosted Enterprise AI Privacy Masking Gateway (Streaming SSE Restoration)](https://1flowbase.taichuy.com/templates/enterprise-ai-privacy-gateway/?utm_source=github&utm_medium=readme)
- [One Self-Hosted Gateway for Claude Code, OpenClaw & Codex (3-Tier Traces & Progressive MCP)](https://1flowbase.taichuy.com/blog/claude-code-openclaw-codex-ai-gateway-logs-mcp/?utm_source=github&utm_medium=readme)
- [Cross-Agent Memory Wiki Template (Structured PostgreSQL Context)](https://1flowbase.taichuy.com/templates/cross-agent-memory-wiki/?utm_source=github&utm_medium=readme)
- [Make GLM-5.2 See Images in Claude Code with 1flowbase](https://1flowbase.taichuy.com/docs/glm-vision/?utm_source=github&utm_medium=readme)
- [Full Documentation Directory](https://1flowbase.taichuy.com/docs/?utm_source=github&utm_medium=readme) · [Interactive Product Tour](https://1flowbase.taichuy.com/?utm_source=github&utm_medium=readme)

---

## Repository Layout

```text
web/          Frontend root, powered by pnpm + Turbo
api/          Rust backend workspace
api/apps/     Backend service entry points
api/crates/   Shared backend crates
api/plugins/  Plugin source workspace, HostExtension manifests and templates
docker/       Local middleware orchestration and self-hosted service stack
scripts/      Repository-level development, testing, verification, and debugging scripts
```

---

## Contributing

Community contributions are very welcome. Before submitting a Pull Request, please run the following verification script:

```bash
node scripts/node/verify.js repo
```

Development guidelines:

- [AGENTS.md](./AGENTS.md)
- [web/AGENTS.md](./web/AGENTS.md)
- [api/AGENTS.md](./api/AGENTS.md)

---

## Friends

- [Linux.do](https://linux.do/) - Learn AI, on L Station.
- [openai](https://openai.com/form/codex-for-oss/) - Thanks to the early OpenAI Developer Program for supporting this project.
- [Aionui](https://github.com/iOfficeAI/AionUi) - Remotely control AI from your phone.
- [OfficeCLI](https://github.com/iOfficeAI/OfficeCLI) - Office suite designed for AI Agents.
- [deepseek-pp](https://github.com/zhu1090093659/deepseek-pp) - DeepSeek web chat browser extension.
- [MuseAI](https://github.com/yejiming/MuseAI) - Local AI companion, text adventure, and interactive fiction app.
- [FrontAgent](https://github.com/FrontAgent/FrontAgent) - AI Agent system designed for frontend engineering.
- [RedBox](https://github.com/Jamailar/RedBox) - Localized AI creation workspace for Xiaohongshu creators.

---

## License

The community edition is licensed under [Apache 2.0](./LICENSE) and permits commercial use. The community asks users to keep the logo and links outside the options available in system settings. This request is separate from the license terms. Paid multi-tenancy and commercial white-label support are planned. See the [license guide](https://1flowbase.taichuy.com/license/?utm_source=github&utm_medium=readme).

---

## Contributors

<p align="center">
  <a href="https://github.com/taichuy/1flowbase/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=taichuy/1flowbase&max=50" alt="Contributors" />
  </a>
</p>

---

## Star History

<a href="https://www.star-history.com/?type=date&repos=taichuy%2F1flowbase">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&theme=dark&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=taichuy/1flowbase&type=date&legend=top-left&sealed_token=FqLzVSU8-9DxFglG-qgV59WwozJJfOHYwvjWNeVtnDP8OJ8r8BwvdLCIloKkdrLXWJqUEaD9xkVSr0RkCvzGaIxDYXYX2Zz53ikx7xZkZckNqgevZkOi1A" />
 </picture>
</a>

---

<div align="center">

**If you want Agents to build and operate self-hosted applications across AI, MCP, application backends, and React interfaces — give 1flowbase a Star.**

[Report a Bug](https://github.com/taichuy/1flowbase/issues) · [Request a Feature](https://github.com/taichuy/1flowbase/issues)

</div>
