# CirroPort 桌面端开发

[功能进度](../README.md) · [版本记录](../CHANGELOG.md) · [贡献指南](../CONTRIBUTING.md)

## 源码导航

| 位置 | 职责 |
| --- | --- |
| [desktop/ui](../desktop/ui/) | Slint 主窗口、文件视图、传输、备份、设置和登录页 |
| [desktop/assets](../desktop/assets/) | 设计令牌、通用图标和各平台应用图标 |
| [desktop/build.rs](../desktop/build.rs) | 读取色板并生成全局主题，编译界面和平台资源 |
| [desktop/src](../desktop/src/) | 主线程控制器、事件处理、账号会话、本机目录和离线示例 |
| [desktop/src/platform](../desktop/src/platform/) | Windows 窗口合成和托盘、macOS 材质和菜单栏 |
| [crates/core](../crates/core/) | 网盘接口、条目、分页和目录请求生命周期 |
| [crates/baidu](../crates/baidu/) | 百度网盘目录和文件夹操作适配 |
| [backend](../backend/) | 进程内 Rust 库，保留网盘、传输、加密、备份和事件分发能力 |
| [decrypt-cli](../decrypt-cli/) | 可独立构建的解密工具 |

## 运行与验证

建议使用稳定版 Rust。安装平台编译工具后，在仓库根目录执行以下命令。

```sh
cargo run --locked -p cirroport
cargo run --locked -p cirroport -- --demo
cargo run --locked -p cirroport -- --demo --preview-macos
```

第三条命令只切换布局。在 Windows 上运行它无法验证 AppKit、系统菜单栏或液态玻璃的实际效果。使用 MinGW 且链接器无法处理中文工作目录时，可在当前 PowerShell 会话将构建目录设为纯英文路径。

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'CirroPort-build'
```

桌面工作区、引擎库和独立解密工具各自维护锁文件。调整引擎依赖时同时检查根目录和引擎目录的锁文件。完整的离线测试范围见[贡献指南](../CONTRIBUTING.md)。首次构建完成且依赖已缓存后，可给 Cargo 命令添加 `--offline`。

调试构建可用环境变量 `CIRROPORT_CAPTURE` 指向一个已有的空目录。加上 `--demo` 启动后，客户端自动切换页面，生成十张界面快照并退出。第七张为 980 × 610 的本地文件视图。该功能只在调试构建的示例模式中启用。快照不含系统桌面合成层。更新首页截图时仅使用示例数据，并核对画面。

## 平台行为

| 平台 | 当前实现与验证要点 |
| --- | --- |
| Windows | DWM 切换 Acrylic 和 Mica，失败时显示应用内渐变。速度显示在标题栏和通知区图标的悬停提示中。点击图标恢复窗口并打开传输浮窗。任务栏没有常驻的独立速度文字 |
| macOS | 运行时查找 NSGlassEffectView，在旧版或开启降低透明度时回退到 NSVisualEffectView。使用 NSStatusItem 显示速率。执行 `sh scripts/bundle-macos.sh` 生成带本地临时签名的应用，未经公证 |
| Linux | 使用 Slint 背景和系统目录选择器。未实现托盘，关闭窗口直接退出 |

启动时的主题跟随系统。选择主题、外观或材质后点击「保存设置」持久化。Windows 配置位于 `%APPDATA%\CirroPort\preferences.json`，macOS 使用 `~/Library/Application Support/CirroPort/`，Linux 使用 `$XDG_CONFIG_HOME/CirroPort/` 或 `~/.config/CirroPort/`。偏好文件不含登录凭据。示例模式使用独立数据和临时偏好。

## 账号与请求隔离

Slint 在主线程维护窗口。Tokio 负责网络访问，文件系统读取和密码计算使用阻塞任务线程。每个已连接账号对应独立的 `Arc<dyn Drive>`。切换账号或目录时先取消旧任务、清空可见行，再发起新请求。已经排队的旧响应会由请求标识拦截。翻页失败时保留原有行和游标。

用户主动登录后，客户端在本次进程内持有该会话。关闭登录页或切换登录方式会终止对应轮询并清空输入。访问密码和可选 TOTP 用于锁定当前会话，重启后需要重新设置。

新增网盘时单独实现 `Drive`。目录标识和翻页游标由各自适配器解释。凭证、带签名的链接和原始网络异常不能进入列表模型或可见错误信息。所有多账号功能必须遵循 [LICENSE](../LICENSE) 中的隔离要求。

## 下一步联调

1. 使用专用测试账号验证百度登录、容量、目录翻页和新建目录，检查切换账号后旧请求的处理。
2. 将真实上传、下载与传输浮窗接入账号对应的任务和事件通道，覆盖暂停、重试和恢复。
3. 分别接入备份、离线和分享流程，再扩展其他网盘的真实适配器。接入前在 [README](../README.md) 中标明预览范围。
