---
memory_type: feedback
feedback_category: repository
topic: 插件资产与协议不一致时优先统一规范并升版打包而非底座堆兼容
summary: 插件包内资源路径或清单声明不统一（如 SVG 图标存放/声明差异）属于插件协议规范问题，应先统一插件包规范、升级线上打包并更新本地安装，再由底座按唯一标准契约消费，不在底座堆叠多路径回退兼容。
keywords:
  - plugin-protocol
  - manifest
  - icon-svg
  - package-contract
  - official-plugins
match_when:
  - 发现不同插件类型或历史插件包的资源路径、manifest 字段、目录索引格式不一致时
  - AI 倾向于在 1flowbase 底座写多路径猜测或临时回退兼容以跳过插件重新打包发版时
created_at: 2026-12-04 14
updated_at: 2026-12-04 14
last_verified_at: 2026-12-04 14
decision_policy: direct_reference
scope:
  - scripts/node/plugin
  - api/crates/extension-package-runtime
  - api/crates/control-plane/src/plugin_management
  - /home/taichuy/git/1flowbase-official-plugins
  - /home/taichuy/git/1flowbase-plugins-business
---

# 插件资产与协议不一致时优先统一规范并升版打包

## 时间

`2026-12-04 14`

## 规则

遇到插件包内静态资产（如 `_assets/icon.svg`）、`manifest.yaml` / `collector-manifest.json` 声明或官方目录字段不统一时，将其作为**插件协议规范问题**处理：
1. 先定义唯一的源码存放路径、打包校验规则与清单字段契约；
2. 升级插件版本号并推送触发线上签名打包发布；
3. 更新本地已安装插件版本后，由 `1flowbase` 底座按唯一标准路径/字段读取，不在底座堆叠多路径探测或隐式兼容分支。

## 原因

扩展中心图标缺失诊断中，AI 最初建议在底座同时兼容裸文件名拼接、远程目录回填与品牌硬编码以跳过插件发版；开发者明确纠正这属于插件协议规范未统一问题，若由底座兜底兼容会把协议分裂长期固化到底座代码中。

## 适用场景

- 标准插件（`.1flowbasepkg`）、客户端采集器（`distribution.tar.gz`）与内置插件之间的资产目录或清单字段对齐。
- 插件新增/变更通用元数据（图标、README、i18n、schema UI 资产）且需在扩展中心或运行时统一消费时。
