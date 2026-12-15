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
| [crates/baidu](../crates/baidu/) | 百度网盘目录、配额查询及每个会话独立的下载队列 |
| [backend](../backend/) | 进程内 Rust 库，保留网盘、传输、加密、备份和事件分发能力 |
| [decrypt-cli](../decrypt-cli/) | 可独立构建的解密工具 |

## 运行与验证

建议使用稳定版 Rust。安装平台编译工具后，在仓库根目录执行以下命令。

```sh
cargo run --locked -p cirroport
cargo run --locked -p cirroport -- --demo
cargo run --locked -p cirroport -- --demo --preview-macos
```

第三条命令只切换布局。在 Windows 上运行它无法验证 AppKit、系统菜单栏或液态玻璃的实际效果。在 Windows GNU 工具链下使用中文工作目录时，请从工作区根目录运行下列命令。

```powershell
.\scripts\cargo-windows.cmd test --workspace --locked
.\scripts\cargo-windows.cmd build --locked --release -p cirroport
```

脚本用 `subst` 临时映射工作区的 `target`，让 MinGW 通过英文路径访问编译目录，命令退出时撤销映射。中间产物和程序都在 `target/windows`，临时文件放在 `target/tmp`。脚本保留当前 Rust 工具链和 Cargo 依赖缓存位置。

桌面工作区、引擎库和独立解密工具各自维护锁文件。调整引擎依赖时同时检查根目录和引擎目录的锁文件。完整的离线测试范围见[贡献指南](../CONTRIBUTING.md)。首次构建完成且依赖已缓存后，可给 Cargo 命令添加 `--offline`。

调试构建可用环境变量 `CIRROPORT_CAPTURE` 指向一个已有的空目录。加上 `--demo` 启动后，客户端自动切换页面，生成十三张界面快照并退出。第七张为 980 × 610 的本地文件视图。该功能只在调试构建的示例模式中启用。快照不含系统桌面合成层。更新首页截图时仅使用示例数据，并核对画面。

## 平台行为

| 平台 | 当前实现与验证要点 |
| --- | --- |
| Windows | Windows Composition 分别使用实时背景模糊和壁纸模糊来呈现 Acrylic 通透和 Mica 柔雾。系统材质不可用时回退到应用内渐变。速度显示在标题栏和通知区图标的悬停提示中。点击图标恢复窗口并打开传输浮窗。任务栏没有常驻的独立速度文字 |
| macOS | 运行时查找 NSGlassEffectView，在旧版或开启降低透明度时回退到 NSVisualEffectView。使用 NSStatusItem 显示速率。执行 `sh scripts/bundle-macos.sh` 生成带本地临时签名的应用，未经公证 |
| Linux | 使用 Slint 背景和系统目录选择器。未实现托盘，关闭窗口直接退出 |

启动时的主题跟随系统。选择主题、外观或材质后点击「保存设置」持久化。Windows 配置位于 `%APPDATA%\CirroPort\preferences.json`，macOS 使用 `~/Library/Application Support/CirroPort/`，Linux 使用 `$XDG_CONFIG_HOME/CirroPort/` 或 `~/.config/CirroPort/`。偏好文件不含登录凭据。示例模式使用独立数据和临时偏好。

### Windows 窗口验证

主窗口保留原生拖动和缩放，标题栏由 Slint 绘制。单独的玻璃层不接收输入，也不占用任务栏。它和主窗口共用由主题尺寸和 DPI 算出的圆角。常规窗口外角为 20 个逻辑像素，面板圆角为 12 个逻辑像素，留白为 8 个逻辑像素。最大化时外角为直角。

运行调试版示例快照时，客户端还会核对 Windows 样式、标题栏点击区域、玻璃层位置和四角半径。检查实际合成效果时，在高对比背景上分别切换两种材质，核对以下行为。

- 圆角外的背景清晰可见，搜索框和窗口控制按钮完整，内侧留白连续。
- 拖动标题栏、调整四边大小、双击最大化再还原，玻璃层始终与窗口对齐。
- 点击搜索和账号菜单时窗口不会移动。最小化、收起到托盘或退出后，桌面上不应残留玻璃层。

## 账号与请求隔离

Slint 在主线程维护窗口。Tokio 负责网络访问，文件系统读取和密码计算使用阻塞任务线程。每个已连接账号对应独立的 `Arc<dyn Drive>`。切换账号或目录时先取消旧任务、清空可见行，再发起新请求。已经排队的旧响应会由请求标识拦截。翻页失败时保留原有行和游标。更改排序会作废旧游标，分栏预览使用独立请求。搜索和标签只过滤已载入的项目，避免后台自动读完整个网盘。

用户主动登录后，客户端在本次进程内持有该会话。关闭登录页或切换登录方式会终止对应轮询并清空输入。访问密码和可选 TOTP 用于锁定当前会话，重启后需要重新设置。

新增网盘时单独实现 `Drive`。目录标识和翻页游标由各自适配器解释。凭证、带签名的链接和原始网络异常不能进入列表模型或可见错误信息。所有多账号功能必须遵循 [LICENSE](../LICENSE) 中的隔离要求。

## 百度下载

单项和批量操作使用同一个 Slint 弹窗。「更改」调用系统目录选择器，用户点击「开始下载」后才创建任务。下载目录和冲突策略以本次选择为准，不回写偏好。文件夹按页展开，保留目录层级，并拒绝越界文件名和已有链接。每个登录会话延迟创建独立下载管理器，按账号分配任务和分片。客户端仅在准备和执行下载期间轮询进度，每 500 毫秒最多发起一次定时刷新。任务和断点暂不跨进程保存。

## 下一步联调

1. 使用专用测试账号验证百度容量、超过 100 项的排序与连续加载，检查切换账号后旧请求的处理。
2. 用小文件及多层文件夹验证百度下载、暂停、重试和完成文件校验。随后接入跨重启恢复与真实上传。
3. 分别接入备份、离线和分享流程，再扩展其他网盘的真实适配器。接入前在 [README](../README.md) 中标明预览范围。
