# syntax=docker/dockerfile:1.7

FROM rust:1-slim-bookworm AS builder

ARG TARGETARCH
ARG TARGETOS
# Optional build-machine concurrency; no runtime or production capacity limit.
ARG BUILD_CARGO_JOBS

WORKDIR /workspace/api

RUN apt-get update \
  && apt-get install -y --no-install-recommends build-essential ca-certificates curl pkg-config \
  && dpkg --compare-versions "$(dpkg-query -W -f='${Version}' ca-certificates)" ge '20250419~deb12u2' \
  && rm -rf /var/lib/apt/lists/*

COPY api/Cargo.toml api/Cargo.lock ./
COPY api/apps ./apps
COPY api/crates ./crates
COPY api/vendor ./vendor
COPY api/plugins/capability-plugins/1flowbase/i18n ./plugins/capability-plugins/1flowbase/i18n

RUN --mount=type=cache,id=1flowbase-cargo-registry,sharing=locked,target=/usr/local/cargo/registry \
    --mount=type=cache,id=1flowbase-cargo-git,sharing=locked,target=/usr/local/cargo/git \
    --mount=type=cache,id=1flowbase-rust-target-${TARGETOS}-${TARGETARCH},sharing=locked,target=/workspace/api/target-cache \
    CARGO_TARGET_DIR=/workspace/api/target-cache \
    CARGO_BUILD_JOBS="${BUILD_CARGO_JOBS:-$(nproc)}" \
      cargo build --release -p api-server --bin api-server --bin system_recovery \
    && cp /workspace/api/target-cache/release/api-server /workspace/api/api-server \
    && cp /workspace/api/target-cache/release/system_recovery /workspace/api/system_recovery

FROM alpine:3.22 AS model-pricing-bootstrap

ARG MODEL_PRICING_REPOSITORY=taichuy/1flowbase-official-plugins
# Keep the v2 source snapshot immutable so Docker cache tracks pricing updates.
ARG MODEL_PRICING_REF=df9f7f279b8d2369c52238e66abc6dc964db213a

RUN apk add --no-cache 'ca-certificates>=20261020-r0' git jq

COPY scripts/shell/package-model-pricing-bootstrap.sh /usr/local/bin/package-model-pricing-bootstrap

RUN chmod 0755 /usr/local/bin/package-model-pricing-bootstrap \
  && package-model-pricing-bootstrap \
      "${MODEL_PRICING_REPOSITORY}" \
      "${MODEL_PRICING_REF}" \
      /model-pricing

# The bundled ZIP and receipt are target-independent; fetch and package them natively.
FROM --platform=$BUILDPLATFORM node:24-alpine AS application-template-bootstrap

ARG APPLICATION_TEMPLATE_REPOSITORY=taichuy/1flowbase-official-plugins
# Immutable application template snapshot; changing a package also bumps its release_version.
ARG APPLICATION_TEMPLATE_REF=ab0b821dd31f47bc06cb7e763106315506c908e0

RUN apk add --no-cache 'ca-certificates>=20261020-r0' git curl
COPY scripts/shell/package-application-templates.sh /usr/local/bin/package-application-templates
RUN sh /usr/local/bin/package-application-templates \
      "${APPLICATION_TEMPLATE_REPOSITORY}" \
      "${APPLICATION_TEMPLATE_REF}" \
      /application-templates

FROM node:24-bookworm-slim AS runtime-base

ARG APP_UID=1000
ARG APP_GID=1000

WORKDIR /app

RUN apt-get update \
  && apt-get install -y --no-install-recommends ca-certificates curl gnupg \
  && install -d -m 0755 /usr/share/postgresql-common/pgdg \
  && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc \
    | gpg --dearmor -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.gpg \
  && echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.gpg] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" \
    > /etc/apt/sources.list.d/pgdg.list \
  && apt-get update \
  && apt-get install -y --no-install-recommends postgresql-client-18 \
  && /usr/lib/postgresql/18/bin/pg_dump --version | grep -Eq 'PostgreSQL\) 18[.]' \
  && /usr/lib/postgresql/18/bin/pg_restore --version | grep -Eq 'PostgreSQL\) 18[.]' \
  && apt-get purge -y --auto-remove curl gnupg \
  && dpkg --compare-versions "$(dpkg-query -W -f='${Version}' ca-certificates)" ge '20250419~deb12u2' \
  && rm -rf /var/lib/apt/lists/* \
  && groupmod --gid "${APP_GID}" --new-name flowbase node \
  && usermod --uid "${APP_UID}" --gid "${APP_GID}" --login flowbase \
    --home /home/flowbase --move-home --shell /usr/sbin/nologin node

# MALLOC_ARENA_MAX only affects the C/glibc allocator; _RJEM_MALLOC_CONF targets
# the Linux GNU host's prefixed global jemalloc.
ENV MALLOC_ARENA_MAX=8
ENV _RJEM_MALLOC_CONF="thp:never,background_thread:true"

ENV API_POSTGRES_PG_DUMP_PATH=/usr/lib/postgresql/18/bin/pg_dump \
    API_POSTGRES_PG_RESTORE_PATH=/usr/lib/postgresql/18/bin/pg_restore \
    API_MODEL_PRICING_BOOTSTRAP_ROOT=/app/api/resources/model-pricing \
    API_APPLICATION_TEMPLATE_ROOT=/app/api/resources/application-templates \
    API_LOCAL_TERMINAL_DISABLED=true

COPY api/plugins /app/api/plugins
COPY --chmod=0755 docker/deployment/initialize.sh /usr/local/bin/1flowbase-initialize
COPY --chmod=0755 docker/deployment/api-start.sh /usr/local/bin/1flowbase-api-start
COPY --from=model-pricing-bootstrap /model-pricing /app/api/resources/model-pricing
COPY --from=application-template-bootstrap /application-templates /app/api/resources/application-templates
RUN mkdir -p \
    /app/api/storage \
    /app/api/plugins/packages \
    /app/api/plugins/installed \
    /app/api/plugins/host-extension/dropins \
  && chown -R flowbase:flowbase /app

USER flowbase

EXPOSE 7800

ENTRYPOINT ["/usr/local/bin/api-server"]

FROM runtime-base AS runtime

COPY --from=builder /workspace/api/api-server /usr/local/bin/api-server
COPY --from=builder /workspace/api/system_recovery /usr/local/bin/system_recovery

FROM runtime-base AS runtime-prebuilt

ARG TARGETARCH

COPY --from=api_server_binaries /${TARGETARCH}/api-server /usr/local/bin/api-server
COPY --from=api_server_binaries /${TARGETARCH}/system_recovery /usr/local/bin/system_recovery
