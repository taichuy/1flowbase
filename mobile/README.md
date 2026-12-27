# 1flowbase Android Gecko 客户端

支持 Android 10+ 的 arm64-v8a 和 x86_64 设备。APK 内置 Mozilla GeckoView `162.0.20261218144139`，页面和动态 React 区块共用 Firefox 移动内核。支持 HTTP 与 HTTPS，HTTP 明文传输且无法验证站点身份，请仅在可信网络连接可信站点，使用根地址（可带端口），不要输入 API 路径。手机须能访问站点，HTTPS 须信任证书。测试连接读取 `/api/public/auth/login-entries` 的成功响应，不提交凭据。切服先关闭 GeckoSession，再清理 Gecko 浏览数据（含 Cookie、网页存储和缓存），未保存的页面内容会丢失；不做多账户或离线同步。

## 正式包与预演

版本取仓库根目录 `VERSION`，`versionCode = major × 1000000 + minor × 1000 + patch`。正式版 `com.flowbase.mobile` 和调试版 `.preview` 独立安装。

`native-release.yml` 选择 `android` 可单独构建两种 ABI；选择 `all` 与五端便携包一起构建。预演不填 `release_tag`，`publish=false`，从本次 Actions 的 `1flowbase-android` 下载两个 APK 和 `1flowbase-android.sha256`。解压后运行 `sha256sum -c 1flowbase-android.sha256`。正式联合发版由 `latest` 的版本发布流程统一上传。

构建只生成未签名包，独立签名步骤使用 Actions Secrets 的 `ANDROID_KEYSTORE_BASE64`（PKCS12）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS` 和 `ANDROID_KEY_PASSWORD`，核对签名证书指纹、包名、版本和 ABI。不得提交密钥、备份 JSON 或签名密码。

## 本地预览构建

在 `mobile/android` 用 JDK 17 执行 `./gradlew :app:assembleDebug`。GeckoView 162 的 AAR 要求 Android SDK Platform 37.2，目标 SDK 仍为 35。AGP 9.1.1 配 Gradle 9.3.1，AGP 官方测试范围到 37.0，构建会提示警告。依赖来自 Google Maven、Maven Central 和 Mozilla Maven。

调试包放在 `app/build/outputs/apk/debug/`。按设备 ABI 选择 `app-arm64-v8a-debug.apk`（约 116 MB）或 `app-x86_64-debug.apk`（约 123 MB）。原生库安装时解压，安装占用大于包体。签名冲突才需卸载旧预览，卸载会清空本地配置。不要提交密钥或 APK。

纯 Kotlin 测试在 `_tests/`。将 `Origin.kt`、`HostState.kt` 与两个测试文件一同编译，编译类路径包含 SDK 的 `android.jar`，分别运行 `com.flowbase.mobile.OriginTestKt` 和 `com.flowbase.mobile.HostStateTestKt`。

## React 区块试用

既有 Web 站点不需要新路由。**只有部署包含本次 Web 改动的前端后**，区块才可以导入 `@1flowbase/mobile`。把下面代码放入受信任的前台 React 区块。普通浏览器无宿主时点击会提示不支持。相机只返回系统提供的 JPEG 缩略图，不自动上传。

```tsx
import React, { useState } from 'react';
import { mobile } from '@1flowbase/mobile';

export default function Block() {
  const [photo, setPhoto] = useState('');
  const [notice, setNotice] = useState('');
  async function capture() {
    if (!mobile.supports('camera.capture')) return setNotice('请用支持拍照的 Android 客户端打开');
    try {
      setPhoto(await mobile.camera.capture());
      setNotice('');
    } catch { setNotice('未取得照片'); }
  }
  return <div>
    <button onClick={capture}>拍照预览</button>
    <button onClick={() => mobile.share({text: '来自 1flowbase'}).catch(() => setNotice('未打开分享'))}>分享</button>
    <p>{notice}</p>
    {photo && <img alt="拍照预览" src={photo} />}
  </div>;
}
```

前端在启动时注册监听器。内置 WebExtension 在主文档 `pageshow` 时连接 GeckoSession，宿主校验来源（协议、主机、端口）后分发两个 MessagePort。`1flowbase.host.v1` 负责状态快照、确认和返回键，`1flowbase.mobile.v1` 首包为 `{capabilities: string[]}`。请求和响应为 JSON 字符串，`{id,method,params}` → `{id,result}` 或 `{id,error}`。握手后调用 `mobile.supports`，可用项仅 `camera.capture`、`share`、`settings.open`，均经过原生确认。信任单位是站点，不是单个区块。同源发布者必须可信。

## 真机验证清单

1. 首启测试错误地址、无效证书和正确站点；保存、登录、杀进程重启，按服务端会话策略恢复。验证软键盘、返回、外链和分享。仅支持站内登录；外部 OAuth 回跳未接入。
2. 打开现有带模块依赖的 React 页面，检查 Worker 编译、动态模块、首屏和内存。修改线上区块并刷新，不重打 APK。检查查询、写入、已有事件流、断网与后台恢复；没有额外的原生同步服务。
3. 测试上述拍照、取消、分享，切页后旧请求不可回传。测试系统文件选择。系统下载仅支持不需要 Cookie 的同源链接，不支持 blob 或需会话的下载。
4. 切服验证不能串用会话；其他来源不能接收桥。没有设备或未运行的条目不能作为通过证据。

## 安装与调试

以下以 x86_64 为例，从仓库根目录执行。普通调试使用 Android SDK 自带 adb；Waydroid 已启动时可用其安装命令替代 adb。

```bash
cd mobile/android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-x86_64-debug.apk
adb shell am start -n com.flowbase.mobile.preview/com.flowbase.mobile.MainActivity
# 或：waydroid app install app/build/outputs/apk/debug/app-x86_64-debug.apk
```

MuMu 0 联调时先运行本地 Vite，再执行 `adb -s 127.0.0.1:16384 reverse tcp:3100 tcp:3100`，在应用的服务端设置中保存 `http://127.0.0.1:3100`。Debug 包启用 Gecko 远程调试和控制台日志，可用 `adb -s 127.0.0.1:16384 logcat -s FlowHost GeckoConsole AndroidRuntime` 检查 UA、同一文档的 host.ready、host.snapshot、host.ack 和移动能力列表，以及启动错误。

连接可从设备访问的 HTTP 或 HTTPS Web 根站点，Web 代理应同时指向匹配的开发 API。模拟器里的 localhost 不是宿主机。不要跳过证书检查。先核对登录列表，再登录检查“我的 → 后台设置 → 系统设置 → 移动端设置”。若返回 `console_route_unregistered`，检查正在运行的 API 二进制版本、迁移和代理目标，而不是仅重启 Web。调试日志不要采集 Cookie、密码或原生消息内容。

## 终端协议第一阶段

- [终端选择和页面导航](../web/app/src/shared/surface/index.ts)：`FlowbaseAndroid/2` 是宿主外观标识，与 APK 版本和能力协议版本分开。渲染顺序为 Android 专用 → APP 通用 → 非桌面自适应 → 默认 Web。浏览器即使窄屏也不使用 APP 专属实现。注册表只选表现层，鉴权保留在原路由和后端。
- [页面容器](../web/app/src/app-shell/mobile/MobilePage.tsx)：`/me` 在 APP 里是个人中心；`tab=ai` 和 `tab=inbox` 是独立一级页面。`panel` 仅接受 workspace、admin、role、language、help。后台目录和工作空间搜索使用整页（左上返回、右上关闭），角色、语言、帮助使用底部抽屉，复用 Router 历史和滚动恢复，不增加 `/m` 路径。资料、系统设置复用 Web 业务实现，服务端设置由原生界面承载。首页、AI、消息、我的只在一级页面显示，刷新和分享在业务页更多菜单。
- `/settings/system` 的移动端配置通过 `GET/PUT /api/console/settings/mobile-navigation` 管理，按工作空间保存页面 ID，读时按访问权限过滤。未指定首页沿用默认页。APP 内图标不修改安装图标。首期展示协议仅针对自有页面，客户 React 区块沿用原渲染，由客户自行适配布局和交互，尚不包含终端专属区块编辑、iOS 或鸿蒙宿主。
