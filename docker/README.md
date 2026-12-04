# 1flowbase Docker

全新部署也可使用 [单文件 Compose 入口](deployment/README_CN.md)，由 API 镜像内置脚本初始化挂载目录和配置；需要包含该脚本的新版本镜像。

## 仅启动中间件

```powershell
Copy-Item .\middleware.env.example .\middleware.env
docker compose -f .\docker-compose.middleware.yaml up -d
```

当前默认本地中间件只包含 PostgreSQL。Redis 不作为默认依赖；后续通过 Redis HostExtension / infra plugin 接入。RustFS 不作为默认依赖；对象存储由后台文件存储配置选择，默认使用本地存储。

内置数据库默认使用 PostgreSQL 18。PostgreSQL 18 官方镜像把持久化根目录改为 `/var/lib/postgresql`，实际数据位于版本化子目录。若挂载目录根部存在 PostgreSQL 17 或更早版本的 `PG_VERSION`，容器会拒绝初始化，避免旧数据被忽略后静默启动为空库。主版本升级必须先保留原目录，并通过 `pg_dump` / `pg_restore` 或 `pg_upgrade` 显式迁移；不能只修改镜像 tag。

默认映射端口：

- PostgreSQL: `35432`

`docker/sandbox/config.yaml` 是默认 / reference sandbox backend 的配置模板，后续如果要接代理、限网或更严格隔离，可以直接在这里扩展。它当前更适合作为可选参考执行后端，而不是普通 workflow 开发的硬前置依赖。

## 使用 GHCR 镜像启动整套服务

新机器可以直接启动：

```bash
cd docker
cp .env.example .env
docker compose up -d
```

如果本机只有旧版 Compose，也可以把 `docker compose` 替换为 `docker-compose`。

### 从单文件备份迁移到新机器

在旧部署的“系统备份”中创建并下载备份文件。默认备份是高敏感文件：持有文件的人可以恢复其中的数据和已保存的连接凭据，请只通过受控渠道传输和保存。从仓库根目录在新机器只需要选择这一个文件：

```bash
sh scripts/shell/docker-deploy.sh --restore-backup /safe/path/system.1fb-backup --pull --start
```

Windows PowerShell：

```powershell
./scripts/powershell/docker-deploy.ps1 -RestoreBackup C:\safe\system.1fb-backup -Pull -Start
```

如果创建备份时设置了密码，在两条命令中额外提供 `--restore-password` / `-RestorePassword`（也可使用 `FLOWBASE_RESTORE_PASSWORD`）。部署会在 API 首次启动前预检并恢复；若预检或恢复失败，脚本会停止，不会把一个已有目标部署静默覆盖。普通迁移不需要复制旧 `.env` 或保存额外密钥。

本地快速体验可以使用开发 compose，它保留本地默认密码并以 development 模式启动：

```bash
cd docker
docker compose -f docker-compose.dev.yaml up -d
```

生产部署或需要固定配置时，使用统一配置模板：

```bash
cd docker
cp .env.example .env
```

编辑 `.env`，重点修改：

- `POSTGRES_PASSWORD`
- `API_PROVIDER_SECRET_MASTER_KEY`
- `BOOTSTRAP_ROOT_PASSWORD`

生产 compose 对这些敏感配置使用必填校验；缺少 `.env` 或关键 secret 时会直接失败，不再使用默认密码启动。然后启动：

```bash
docker compose up -d
```

### 使用外部 PostgreSQL

一键部署脚本会先询问数据库模式：直接回车或选择 `1` 使用内置 PostgreSQL；选择 `2` 使用外部 PostgreSQL。外部模式会继续询问 PostgreSQL 的 host/IP、端口、database、账号、密码和 `sslmode`，并写入 `API_DATABASE_URL`。

也可以在 `docker/.env` 中手动配置：

```env
DATABASE_MODE=external
EXTERNAL_POSTGRES_HOST=db.internal.example
EXTERNAL_POSTGRES_PORT=5432
EXTERNAL_POSTGRES_DB=1flowbase
EXTERNAL_POSTGRES_USER=flowbase
EXTERNAL_POSTGRES_PASSWORD=change-me
EXTERNAL_POSTGRES_SSLMODE=prefer
API_DATABASE_URL=postgres://flowbase:change-me@db.internal.example:5432/1flowbase?sslmode=prefer
```

外部模式不启动 compose 内置的 `db` 服务：

```bash
docker compose -f docker-compose.external-db.yaml pull
docker compose -f docker-compose.external-db.yaml up -d
```

注意：外部数据库地址必须能从 Docker 容器网络访问。`127.0.0.1` 在容器内通常指向容器自身，不是宿主机或内网数据库；如果数据库在宿主机上，按 Docker Desktop / Docker Engine 的网络规则使用可达的宿主机地址。

默认 Docker 部署使用 HTTP，并设置 `API_COOKIE_SECURE=false`。如果通过普通 HTTP 内网地址测试登录，例如 `http://192.168.31.25:3200`，可以在 `docker/.env` 中设置：

```env
WEB_PORT=3200
API_ALLOWED_ORIGINS=http://localhost:3200,http://127.0.0.1:3200,http://192.168.31.25:3200
API_COOKIE_SECURE=false
```

浏览器访问入口使用 HTTPS 时（包括外层 nginx 提供 HTTPS、内部仍使用 HTTP），应设置 `API_COOKIE_SECURE=true`。此设置只要求浏览器通过 HTTPS 发送会话 Cookie，不要求内部 API 链路使用 HTTPS。普通 HTTP 入口应使用 `false`，否则浏览器可能拒绝保存 `Secure` session cookie，表现为登录接口返回成功，但刷新 `/api/console/me` 时仍然是未登录。

镜像版本、端口、数据库、API 和初始化 root 账号配置都集中在 `docker/.env.example`。不再需要复制旧的分组件 env 文件。

官方插件默认要求官方签名校验，`API_OFFICIAL_PLUGIN_SIGNATURE_REQUIRED=true` 会拒绝未签名或无法用 trusted key 验证的官方 / 镜像源插件。自托管环境明确接受风险时可设为 `false`；此时仍校验 registry 中的 `sha256` checksum，未验证包会标记为 `unverified`。

默认服务：

- `web`: `http://127.0.0.1:3100`
- `api`: compose 内部 `http://api:7800`
- `db`: compose 内部 `db:5432`

默认镜像：

- `ghcr.io/taichuy/1flowbase-web:${FLOWBASE_WEB_VERSION}`
- `ghcr.io/taichuy/1flowbase-api-server:${FLOWBASE_API_SERVER_VERSION}`

默认使用每个组件镜像的 `latest` tag；生产部署或需要可复现回滚时，可以在 `.env` 里把单个组件 pin 到具体版本，例如 `FLOWBASE_WEB_VERSION=v0.1.1`。
官方镜像发布 `linux/amd64` 和 `linux/arm64` manifest，Docker 会按本机平台自动选择。部署脚本在拉取或启动前会检测有效 Docker 平台，并提前提示当前 tag 是否缺少对应 manifest；如果需要临时强制使用 x86 镜像，可以设置 `DOCKER_DEFAULT_PLATFORM=linux/amd64`。

`web` 镜像内置 nginx，用于托管前端静态文件并把 `/api`、`/health`、`/openapi.json` 反代到 `api:7800`。生产部署默认不挂载后端二进制和前端 `dist`，这些构建产物必须随镜像 tag 发布。

默认持久化和可编辑配置都在 `docker/` 下：

- `postgres/data/pgdata/`: PostgreSQL 数据
- `api/storage/`: API 本地文件存储
- `api/plugins/packages/`: 插件包缓存
- `api/plugins/installed/`: 插件安装产物
- `api/plugins/host-extension/dropins/`: HostExtension drop-in 目录
- `web/nginx/nginx.default.conf`: 启动时自动导出的当前镜像默认模板（每次启动刷新）
- `web/nginx/nginx.conf`: 可选的持久化 nginx 覆盖配置（升级不覆盖）
- `web/external-npm/`: 当前 External npm Pack 的唯一只读挂载目录

注意：不要把整个 `api/plugins` 挂载到容器里；镜像内置的 `api/plugins/host-extensions` 和 `api/plugins/sets` 是启动所需的官方插件工作区，只挂载上面的可写子目录。

Nginx 配置统一挂载整个 `web/nginx/` 目录，空目录可直接启动；没有自定义覆盖时自动使用新版镜像默认配置。自定义、检查与旧文件挂载的迁移步骤见 [Nginx 配置与升级](deployment/README_CN.md#nginx-配置与升级)。

### API 进程的 glibc 内存保留

Bookworm API 镜像与 Linux 的 `node scripts/node/dev-up.js` 默认在启动前设置 `MALLOC_ARENA_MAX=8`，限制 glibc 分配区数量，减少长会话临时分配后保留的空闲堆页。它不是 RSS 上限，也不改变业务缓存或请求超时；非 glibc 分配器不受此参数控制。更低的值可能进一步降低内存，但增加线程间锁竞争，应按实际并发负载验证。

API 进程在 Linux/glibc 下每 60 秒检查一次 RSS；超过 1 GiB 时调用 `malloc_trim(0)` 归还已空闲的 arena 页。它只归还分配器中的空闲页，不释放仍被请求、缓存或 worker 持有的数据。长会话验证中可对照 `idle allocator pages reclaimed` 的回收前后 RSS；若回收后仍持续增长，需继续排查存活对象。

开发启动允许 API `.env`、shell 环境、service override 依次覆盖默认值。容器可用 `docker run -e MALLOC_ARENA_MAX=...`，或在 Compose 的 `api.environment` 中显式覆盖；仅向 Compose 插值用的 `.env` 添加字段不会自动传入容器。设为 `0` 可恢复 glibc 自身的 arena 上限策略。直接运行二进制或 `cargo run` 时，需自行在进程启动前设置环境；应用启动后再加载 dotenv 不能可靠配置已初始化的分配器。

Linux GNU API 进程的全局 jemalloc 使用 `_RJEM_MALLOC_CONF`。API 镜像默认使用 `thp:never,background_thread:true`；三个 Compose 入口均可通过 `API_JEMALLOC_CONF` 覆盖。宿主启动插件 worker 时只剥离 `_RJEM_MALLOC_CONF`，不改变 worker 的其他环境变量。

### 部署 External npm Pack

扩展依赖由 [`taichuy/1flowbase-web-external-npm`](https://github.com/taichuy/1flowbase-web-external-npm) 在本地或 CI 预构建。服务器不运行 npm，也不保存扩展包历史：

```bash
docker compose stop web
rm -f web/external-npm/manifest.json
rm -rf web/external-npm/assets
tar -xzf external-npm-pack.tar.gz -C web/external-npm/
docker compose up -d web
```

归档内只有当前 `manifest.json` 和 `assets/`。更新时应先清空 `web/external-npm/` 中旧的 manifest 与资产，再整体解压新归档；需要回退时重新部署运维侧保留的旧归档。

## 反向代理缓存 / Reverse-proxy caching

- `/api/console/` 返回当前用户、工作区及可变权限数据，外层 Nginx / CDN 不应共享缓存这些响应。API 对未显式声明缓存策略的 Console 响应发送 `Cache-Control: private, no-store`；已有私有 ETag 重验证策略保持不变。
- 若部署平台启用了反向代理缓存，应对 `/api/console/` 关闭缓存，并保留上游 `Cache-Control`，不要用 `proxy_ignore_headers Cache-Control` 覆盖它。静态 hash 资源的长缓存不受此限制。
- 从旧版本升级时，清理此前缓存的 Console URL 或等待其过期；新响应头无法撤回代理已经存储的旧响应。验收时在“动态路由”全选、连续勾选并刷新，核对读取结果与保存结果一致，权限读取不再返回共享缓存 `HIT`。否则可能出现“保存成功，勾选回退”，后续整表保存还会覆盖先前的选择。

- `/api/console/` returns actor/workspace-specific, mutable authorization data. Do not place these responses in a shared Nginx/CDN cache. Console responses without an explicit cache policy default to `Cache-Control: private, no-store`; existing private ETag revalidation policies remain unchanged.
- Disable proxy caching for `/api/console/` and honor the upstream `Cache-Control` header; do not override it with `proxy_ignore_headers Cache-Control`. Long-lived caching for hashed static assets is unaffected.
- On upgrade, purge previously cached Console URLs or wait for them to expire. New headers cannot retract an already stored response. Verify select-all, consecutive permission changes and reloads: readback must match the saved selection and permission reads must not report a shared-cache `HIT`. Stale readback can otherwise undo checkmarks and cause the next full-replacement save to overwrite earlier selections.

## 本地构建代理

`node scripts/node/build-local-deploy-images.js` 会把当前 shell 的大小写
`HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY`、`NO_PROXY` 传入 Docker 构建步骤。
代理值通过 Docker 预定义 build args 传递，不写进 Dockerfile 或最终镜像环境。

在 Linux 上使用本地 Unix socket Docker daemon 且代理监听 loopback 地址时，
脚本自动使用 host 构建网络，使容器能访问宿主机代理。
可用 `FLOWBASE_DOCKER_BUILD_NETWORK` 显式覆盖；远程 daemon、Docker Desktop
或自定义 buildx builder 需要使用构建端可达的代理地址和适用的网络配置。

缺少 buildx 时，脚本生成的临时 Dockerfile 会移除 cache mount 和仅供 CI 使用的
`runtime-prebuilt` 阶段，保留从当前源码构建的 `runtime` 目标。

前端依赖安装的单次请求超时为 300 秒、失败重试 3 次、网络并发为 8，仍使用
官方 npm registry 和 frozen lockfile。安装校验脚本在安装层提前复制并正常执行。

## 本地构建缓存

CI、原生安装包构建与 `build-local-deploy-images` 会在构建前通过 `git ls-remote` 自动解析官方仓库 `main` 最新提交 SHA 并通过构建参数传入，`docker/api-server.Dockerfile` 中的 `MODEL_PRICING_REF` 仅作为离线或裸 `docker build` 的不可变兜底快照（不要把 `main` 等可变分支名直接写进 Dockerfile 以免缓存永久命中）。打包脚本会拒绝非 v2 的价格文件，避免构建成功后 API 才因格式不兼容退出。

Dockerfile 已启用 BuildKit cache mount：

- Rust 镜像缓存 cargo registry、git checkout 和 release `target` 中间产物。
- web 镜像缓存 pnpm store，并把依赖安装层和源码层拆开。

第一次本地构建仍然会慢；之后只改业务源码时，会复用依赖下载和大部分中间编译产物。

本地需要 Docker BuildKit/buildx 可用。先确认：

```bash
docker buildx version
```

从仓库根目录手动构建：

```bash
docker buildx build --load --target runtime -f docker/api-server.Dockerfile -t ghcr.io/taichuy/1flowbase-api-server:local .
docker buildx build --load -f docker/web.Dockerfile -t ghcr.io/taichuy/1flowbase-web:local .
```

使用本地镜像启动：

```bash
cd docker
FLOWBASE_WEB_VERSION=local FLOWBASE_API_SERVER_VERSION=local docker compose up -d
```

CI 使用 buildx 发布 `linux/amd64` 和 `linux/arm64` 镜像，并复用 GitHub Actions cache。使用 `node scripts/node/cli/bump-version.js` 同步更新 `VERSION`、前端和后端版本，再按现有流程合入 `latest`，会自动同时构建 Docker 镜像与 Windows/Linux/macOS 五个平台的原生包。版本必须一致；镜像和原生验证都通过后，同一个正式 GitHub Release 提供镜像说明和原生下载。普通不改版本的提交不会新建原生发行；手动单组件镜像构建保持独立。

## 内置应用模板

后端镜像包含官方 `applications-demo/@taichuy/gateway-demo` 版本化模板，启动时在依赖与工作区就绪后初始化；新版本直接覆盖模板对应的页面、应用、数据模型定义和 MCP 配置，并新增缺失对象。不会删除模板之外的资源或同步业务数据记录。

在部署 `.env` 设置 `API_APPLICATION_TEMPLATE_AUTO_UPDATE=false`，可同时关闭空库初始化与已有库自动升级。扩展中心“应用模板”保留手动安装入口。恢复为 `true` 后重启后端即可继续自动同步。

`API_APPLICATION_TEMPLATE_ROOT` 指定镜像模板目录，默认镜像路径 `/app/api/resources/application-templates`。CI、原生包发布与本地构建脚本会自动解析 `taichuy/1flowbase-official-plugins` 最新已签名提交并传入 `APPLICATION_TEMPLATE_REF`（`Dockerfile` 默认值为离线兜底快照）；模板变更须递增其 `release.release_version`。同版本不同内容会拒绝更新，失败不会记录成功版本。
