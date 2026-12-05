---
memory_type: project
topic: 扩展中心插件 SVG 图标统一包协议与首字母兜底边界
summary: 确认平衡方案：源码统一放 _assets/icon.svg，标准与内置插件声明 icon: _assets/icon.svg，终端采集器签名包平铺 icon.svg，目录与已装接口统一输出 SVG Data URI，无图标插件（如私有商业插件或测试固件）返回 null 走首字母兜底。
keywords:
  - plugin-icon
  - extension-center
  - icon-svg
  - client-collector
  - official-plugins
match_when:
  - 新增或发布标准插件、内置能力插件或终端采集器需要配置图标时
  - 修改扩展中心或模型供应商插件图标读取、目录索引生成或私有插件仓库发版范围时
created_at: 2026-12-04 16
updated_at: 2026-12-04 16
last_verified_at: 2026-12-04 16
decision_policy: verify_before_decision
scope:
  - scripts/node/plugin
  - api/crates/domain/src/client_collector.rs
  - api/crates/control-plane/src/plugin_management
  - api/crates/api/plugins-models/src/routes/plugins_and_models
  - /home/taichuy/git/1flowbase-official-plugins
---

# 扩展中心插件 SVG 图标统一包协议与首字母兜底边界

## 标题

统一插件包 `_assets/icon.svg` 协议并保持无图标插件首字母兜底

## 时间

`2026-12-04 16`

## 谁在做什么

开发者确认采用“平衡方案”治理扩展中心插件图标缺失问题，覆盖 `1flowbase` 内置插件与公开仓 `taichuy/1flowbase-official-plugins` 全部 23 个插件（17 个标准运行时插件 + 6 个终端采集器），私有商业插件仓 `1flowbase-plugins-business` 暂不纳入本次强制补图发版范围。

## 为什么这样做

1. 源码统一存放于 `<plugin_root>/_assets/icon.svg`；标准 `.1flowbasepkg` 与内置插件仅接受 `icon: _assets/icon.svg`，终端采集器因平铺归档约束在签名包内校验并封装平铺成员 `icon.svg`。
2. 底座与官方目录统一输出自包含 `data:image/svg+xml;base64,...`，彻底消除相对路径不可渲染、`raw.githubusercontent.com` 国内直连失败及 `managed_service.feature.icon` 菜单语义名（如 `"monitor"`）串入卡片图标的问题。
3. 未声明或未提供规范 SVG 的插件统一返回 `icon: null`，由前端卡片首字母徽标兜底。

## 为什么要做

此前插件 `manifest.yaml` 混用裸文件名 `icon.svg`、采集器未将图标打入签名分发包、底座又把菜单图标 token 误作插件图标回退，导致扩展中心已安装页全部无法显示真实插件矢量图标。

## 截止日期

`2026-12-04 16` 已在公开插件仓完成全量升版发包并在 `1flowbase` `dev` 分支落地；后续私有商业插件按需补充 `_assets/icon.svg` 即可自动生效。

## 决策背后动机

遵循插件协议规范优先与奥卡姆剃刀原则：把资产位置收敛为单一包契约并重发线上包，避免在底座长期维护多路径探测、远程回填或硬编码品牌映射。

## 关联文档

- `.memory/feedback-memory/repository/2026-12-04-plugin-package-contract-unify-before-host-compat.md`
