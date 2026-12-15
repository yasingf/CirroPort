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
| [crates/baidu](../crates/baidu/) | 百度网盘目录、容量、创建分享、分段预览及每个会话独立的下载队列 |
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

调试构建可用环境变量 `CIRROPORT_CAPTURE` 指向一个已有的空目录。加上 `--demo` 启动后，客户端自动切换页面，生成十五张界面快照并退出。第七张为 980 × 610 的本地文件视图。该功能只在调试构建的示例模式中启用。快照不含系统桌面合成层。更新首页截图时仅使用示例数据，并核对画面。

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

正常启动会锁定本机资料目录，防止多个实例同时写入断点。扫码和 Cookie 登录共用「在此设备上保持登录」开关，只有勾选的账号会连同活动账号标识写入系统凭据存储。Windows 的凭证文件为 `%LOCALAPPDATA%\CirroPort\accounts.dpapi`，只使用当前用户的 DPAPI。Mac 通过 Security.framework 访问钥匙串，Linux 使用 `/usr/bin/secret-tool` 访问 Secret Service，安装后需要可用的桌面密钥环。系统凭据存储失败时给出提示，不回退到明文。关闭登录页或切换登录方式会终止对应轮询并清空输入。访问密码和可选 TOTP 用于锁定当前会话，重启后需要重新设置。

新增网盘时单独实现 `Drive`。目录标识和翻页游标由各自适配器解释。凭证、带签名的链接和原始网络异常不能进入列表模型或可见错误信息。所有多账号功能必须遵循 [LICENSE](../LICENSE) 中的隔离要求。

## 百度下载

单项和批量操作使用同一个 Slint 弹窗。「更改」调用系统目录选择器，用户点击「开始下载」后才创建任务。下载目录和冲突策略以本次选择为准，不回写偏好。文件夹按页展开，保留目录层级，并拒绝越界文件名和已有链接。每个登录会话延迟创建独立下载管理器，按账号分配任务和分片。客户端仅在准备和执行下载期间轮询进度，每 500 毫秒最多发起一次定时刷新。

桌面队列仅使用元数据和 WAL，跳过历史数据库、迁移和归档任务。每个账号保存在应用状态目录下的 `downloads/baidu/<uid>`。Windows 使用 `%LOCALAPPDATA%\CirroPort`，macOS 使用 `~/Library/Application Support/CirroPort`，Linux 使用 `$XDG_STATE_HOME/CirroPort` 或 `~/.local/state/CirroPort`。断点包含任务状态、云端路径、文件标识、目标路径和分片进度。不要公开这些文件。

退出进程先取消工作线程，等待写入和分片内进度上报，再刷写日志。恢复前确认登录的账号标识。排队占位记录在真正开始下载时登记分片。重用进度时检查文件标识、大小和分片布局。未完成任务会恢复，手动暂停和失败保留原状态。退出账号会暂停队列。完成后删除恢复记录，当前进程中仍可查看完成行。修改后可单独运行本机分段服务测试。

```sh
cargo test --manifest-path backend/Cargo.toml --lib --locked desktop_exit_and_cold_resume -- --nocapture
```

## 容量、分享与预览

- 容量优先读 PCS 返回的已用和总量。失败后改走网页端接口，并给刷新会话和重试设置时限。已有成功值时保留该账号的上次结果，手动重试失败会提示错误。测试需覆盖空网盘、整数字符串、大容量及缺失字段。
- 「分享」只在用户确认后提交所选路径、有效期和提取码。请求超时不自动重发。每个账号只保留本次登录中创建成功的记录，显示和复制的是百度返回的分享地址，下载签名和登录凭据不会发给播放器。
- 文本只读开头 64 KiB，按行渲染。播放视频时临时监听 `127.0.0.1` 的随机端口，地址只对应当前文件。仅接受路径匹配的 GET、HEAD 和单区间读取。每次上游请求最多覆盖 4 MiB，收到的数据直接写入播放器连接。最多三个连接，关闭弹窗会取消当前读取。没有连接两分钟后停止监听。
- Windows 根据常见目录、App Paths 与已安装应用记录查找 mpv.net、mpv、VLC、PotPlayer、MPC-HC、MPC-BE 和 Windows Media Player。Mac 优先 IINA，Linux 优先 mpv。可手动选择程序，绑定到当前用户的偏好文件。选择后立即保存播放器路径，不会顺带保存其他设置修改。若无法自动唤起，可在播放弹窗复制仅本机可用的地址。视频预览不包含播放器或解码库。

### 复测 Windows 外部播放器

关闭已有的 mpv.net 窗口，准备一个超过 95 秒的无声 MP4 样片。将环境变量 CIRROPORT_TEST_MP4 指向样片的绝对路径，在仓库根目录执行以下命令。

```powershell
.\scripts\cargo-windows.cmd test -p cirroport --lib --locked installed_player_streams_and_seeks -- --ignored --nocapture
```

这项测试使用真实的播放器检测和本机预览服务。它通过 mpv 的本地 IPC 确认解码器和播放时间，跳转到第 90 秒，随后在播放器仍运行时关闭预览并验证端口释放。测试无需网盘凭证，默认测试套件会跳过此项。

### Windows 内存对照

在 Windows x64 的优化构建中，使用 150% 缩放、默认窗口和测试账号数据。通过本机 HTTP 分段响应模拟下载 192 MiB 文件，目标速率约 25 MiB/s，使用应用的下载队列和磁盘写入逻辑。每轮比对文件内容，取三轮私有工作集中位数。这里没有计入真实登录、外部播放器、真实网盘网络和长时间使用产生的缓存。

| 场景 | 0.2.2-dev | 0.2.3-dev |
| --- | ---: | ---: |
| 下载页空闲 | 11.84 MiB | 10.50 MiB |
| 单个文件下载中 | 13.61 MiB | 12.18 MiB |

另用正式编译的示例文件页检查缩放影响。100% 下从 8.37 降至 7.04 MiB，150% 下从 12.27 降至 11.00 MiB。窗口尺寸和缩放会影响软件渲染所需的像素缓冲。程序内使用定稿 ICO 中的 256 像素图像。下载进度刷新只读取界面需要的字段，列表复用已有行，仅为当前可视范围及少量相邻任务创建控件。

### Windows 单文件体积

本机 GNU x64 发布构建由 22.22 MiB 缩减至 21.52 MiB。按链接映射统计，应用与生成的界面代码约 4.26 MiB，ICU 分词约 2.96 MiB，网盘引擎约 2.38 MiB，字体读取和排版相关模块约 2 MiB。其余包括 Slint、窗口与绘制、网络和 TLS、异步运行时、系统接口及其他数据。优化器会跨模块内联，模块数字只用于定位大项，不代表运行内存。

可在工作区生成本地链接映射，避免把绝对路径写进仓库。

```powershell
.\scripts\cargo-windows.cmd rustc --locked -p cirroport --release --bin cirroport -- -C link-arg=-Wl,-Map,target/cirroport.map
```

## 下一步联调

1. 使用专用测试账号和无敏感内容的样本验证百度容量、分享结果、文本预览和视频拖动播放，再验证超过 100 项的排序与连续加载，检查切换账号后旧请求的处理。
2. 用小文件及多层文件夹验证百度下载、暂停、重试和完成文件校验。验证大文件中途重启、已手动暂停、临时文件缺失和多账号并行恢复，再接入真实上传。
3. 分别接入备份、离线和已有分享转存流程，再扩展其他网盘的真实适配器。接入前在 [README](../README.md) 中标明预览范围。
