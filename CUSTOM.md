# custom 分支开发说明

`custom` 是实际部署使用的分支（当前发布 `v2.7.2.20261225-c97b856f`，镜像 `invokerkael/easytier-custom:2.7.2.20261225-c97b856f`，运行于 192.168.2.1 / 192.168.3.1）。
`main` 保持跟随 EasyTier 上游；所有自定义功能、构建与发布改动集中在 `custom`。

## 一、核心自定义功能

### 1. 上游代理协议（Upstream Proxy）
- 原生实现 HTTP CONNECT、HTTPS CONNECT 与 SOCKS4/4a/5 上游代理 profile，共用一套 GUI 配置编辑器。
- 支持命名 profile、可选且经过校验的 HTTP CONNECT `Host` 头、HTTPS 自签名证书显式放行、代理配置持久化。
- 修正 peer 身份保持、防止静默直连绕过；运行中实例的 RPC 回读保留代理 profile。
- HTTP 代理 IPv4 / IPv6 地址独立重试；上游代理面板与单条 profile 可折叠。
- 相关测试：SOCKS 握手、HTTPS CONNECT、代理往返、CI 隔离 Docker 与 Android 构建产物验证。

### 2. 独立实例凭据管理（Credential Manager）
- Web 与 GUI 增加独立实例凭据管理（`feat: standalone instance credential manager for Web and GUI`）。

### 3. 自托管 Web 控制台与镜像打包
- Docker 镜像内置 `easytier-web-embed`，打包原版上游 Web 控制台，并恢复自托管 API host 选择。
- 同一次提交构建 Docker Web 与核心产物，避免前后端版本漂移。

### 4. UDP STUN 行为修复保留
- 每月合并上游时保留 `fix: report UDP STUN result without TCP`（不通过 TCP 回退上报 STUN 结果）。

## 二、构建与发布定制
- `custom-build.yml` 自定义构建工作流；Windows x64 / Android / Docker 产物按提交构建与验证。
- Android 签名 release 测试 APK 先校验再发布；commit 特定的 HTTP CONNECT 测试 prerelease 与 Docker tag。
- 自动版本化 release（如 `v2.7.0.2`、`v2.7.1`、`v2.7.2.20261225-c97b856f`），每月 1 日同步上游并保留上述自定义。
- 移除了 macOS core / GUI 发布目标，避免无关构建负担。

## 三、随上游同步合入的上游改动（节选）
- 2.7.2：DERP overlay peer 发现与 client-only 模式、Magic DNS / TXT 解析、IPv6 与 UDP 绑定修复、QUIC / FEC / OSPF / 性能与依赖升级。
- 2.7.1：系统语言首次启动跟随、WinDivert 线程事件释放、Noise 会话握手防护、Windows UDP 广播 SIO_RCVALL。
- 端口转发规则注释、Web 流量图按连接计算速率、设备级配置作用域等。

## 四、分支与版本对应关系
| 分支 | 用途 |
|---|---|
| `main` | 跟随上游 EasyTier，不承载自定义 |
| `custom` | 自定义功能 + 上游同步 + 线上发布 |

线上运行镜像 revision 与 `custom` 分支 HEAD 一致时即为已验收版本；升级前以镜像 tag 中的 commit 核对。
