# 1flowbase Android 0.3.0 预览

使用 Android 10+ 和更新的系统 WebView。支持 HTTP 与 HTTPS，HTTP 明文传输且无法验证站点身份，请仅在可信网络连接可信站点，使用根地址（可带端口），不要输入 API 路径。手机须能访问站点，HTTPS 须信任证书。测试连接读取 `/api/public/auth/login-entries` 的成功响应，不提交凭据。切服清除 WebView Cookie、网页存储和缓存，未保存的页面内容会丢失；不做多账户或离线同步。

## 构建

在 `mobile/android` 使用 JDK 17、Android SDK 35 和 `./gradlew :app:assembleDebug`，生成 `app/build/outputs/apk/debug/app-debug.apk`。标准 Gradle 构建使用本机调试签名。预览包的临时签名与其他开发机可能不同，签名不一致要先卸载旧预览（会清空本地配置）。不要把密钥或 APK 放入 Git。纯 Kotlin 地址策略测试可用 `kotlinc app/src/main/java/com/flowbase/mobile/Origin.kt _tests/OriginTest.kt -include-runtime -d /tmp/origin.jar && java -jar /tmp/origin.jar`。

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

原生向当前精确来源（协议、主机、端口）的主文档发送 `1flowbase.mobile.v1` 和唯一 MessagePort；首包 `{capabilities: string[]}`。请求和响应为 JSON 字符串，`{id,method,params}` → `{id,result}` 或 `{id,error}`。握手后调用 `mobile.supports`，可用项仅 `camera.capture`、`share`、`settings.open`，均经过原生确认。信任单位是站点，不是单个区块。同源发布者必须可信。

## 真机验证清单

1. 首启测试错误地址、无效证书和正确站点；保存、登录、杀进程重启，按服务端会话策略恢复。验证软键盘、返回、外链和分享。仅支持站内登录；外部 OAuth 回跳未接入。
2. 打开现有带模块依赖的 React 页面，检查 Worker 编译、动态模块、首屏和内存。修改线上区块并刷新，不重打 APK。检查查询、写入、已有事件流、断网与后台恢复；没有额外的原生同步服务。
3. 测试上述拍照、取消、分享，切页后旧请求不可回传。测试系统文件选择。系统下载仅支持不需要 Cookie 的同源链接，不支持 blob 或需会话的下载。
4. 切服验证不能串用会话；其他来源不能接收桥。没有设备或未运行的条目不能作为通过证据。

## 安装与调试

从仓库根目录执行以下命令。普通调试使用 Android SDK 自带 adb；Waydroid 已启动时可用其安装命令替代 adb。

```bash
cd mobile/android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n com.flowbase.mobile.preview/com.flowbase.mobile.MainActivity
# 或：waydroid app install app/build/outputs/apk/debug/app-debug.apk
```

连接可从设备访问的 HTTP 或 HTTPS Web 根站点，Web 代理应同时指向匹配的开发 API。模拟器里的 localhost 不是宿主机。不要跳过证书检查。先核对登录列表，再登录检查“我的 → 后台设置 → 系统设置 → 移动端设置”。若返回 `console_route_unregistered`，检查正在运行的 API 二进制版本、迁移和代理目标，而不是仅重启 Web。调试日志不要采集 Cookie、密码或原生消息内容。

## 终端协议第一阶段

- [终端选择和页面导航](../web/app/src/shared/surface/index.ts)：`FlowbaseAndroid/2` 是宿主外观标识，与 APK 版本和能力协议版本分开。渲染顺序为 Android 专用 → APP 通用 → 非桌面自适应 → 默认 Web。浏览器即使窄屏也不使用 APP 专属实现。注册表只选表现层，鉴权保留在原路由和后端。
- [页面容器](../web/app/src/app-shell/mobile/MobilePage.tsx)：`/me` 在 APP 里是个人中心；`tab=ai` 和 `tab=inbox` 是独立一级页面。`panel` 仅接受 workspace、admin、role、language、help。后台目录和工作空间搜索使用整页（左上返回、右上关闭），角色、语言、帮助使用底部抽屉，复用 Router 历史和滚动恢复，不增加 `/m` 路径。资料、系统设置复用 Web 业务实现，服务端设置由原生界面承载。首页、AI、消息、我的只在一级页面显示，刷新和分享在业务页更多菜单。
- `/settings/system` 的移动端配置通过 `GET/PUT /api/console/settings/mobile-navigation` 管理，按工作空间保存页面 ID，读时按访问权限过滤。未指定首页沿用默认页。APP 内图标不修改安装图标。首期展示协议仅针对自有页面，客户 React 区块沿用原渲染，由客户自行适配布局和交互，尚不包含终端专属区块编辑、iOS 或鸿蒙宿主。
