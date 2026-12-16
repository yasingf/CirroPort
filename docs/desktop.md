# CirroPort 桌面端开发

[功能进度](../README.md) · [版本记录](../CHANGELOG.md) · [贡献指南](../CONTRIBUTING.md)

## 源码导航

| 位置 | 职责 |
| --- | --- |
| [desktop/ui](../desktop/ui/) | Slint 主窗口、文件视图、传输、备份、设置和登录页 |
| [desktop/assets](../desktop/assets/) | 设计令牌、通用图标和各平台应用图标 |
| [desktop/build.rs](../desktop/build.rs) | 读取色板并生成全局主题，编译界面和平台资源 |
| [desktop/src](../desktop/src/) | 主线程控制器、事件处理、账号会话、本机目录和离线示例 |
| [desktop/src/reader.rs](../desktop/src/reader.rs) 和 [reader/](../desktop/src/reader/) | 预览来源与任务生命周期、图片解码、PDF 分页、Office 文字提取 |
| [desktop/src/platform](../desktop/src/platform/) | Windows 窗口合成和托盘、macOS 材质和菜单栏 |
| [crates/core](../crates/core/) | 网盘接口、条目、分页和目录请求生命周期 |
| [crates/baidu](../crates/baidu/) | 百度网盘目录、容量、创建分享、预览读取及每个会话独立的下载队列 |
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

## 打包与验收

**Windows x64** 使用 PowerShell 7 和 WiX Toolset 3.14.1。给 `-WixBin` 指定包含 `candle.exe`、`light.exe` 和 `WixUIExtension.dll` 的目录。在仓库根目录执行下列命令。

```powershell
pwsh -File scripts/package-windows.ps1 -WixBin .\target\package-tools\wix
cargo test --locked -p cirroport --features portable
```

脚本分别构建带 `portable` 特性的便携版和普通安装版，检查架构、版本和版本标记，再输出到 `target/dist`。仅重新打包本轮编译的程序时可加 `-SkipBuild`。便携 ZIP 使用文件白名单，不打包用户的 `Data`。MSI 默认安装到 `%LOCALAPPDATA%\Programs\CirroPort`，沿用已有普通版资料。检查安装包解出的 EXE 与构建产物哈希是否相同，再用隔离的测试目录分别启动两个版本，确认只有便携版在程序旁创建 `Data/desktop.lock`。便携版的偏好、账号文件和 `downloads/baidu` 断点均在该目录内。移动程序不会重写已保存的下载路径。

**macOS** 在 Mac 上执行 `sh scripts/bundle-macos.sh` 可构建本机架构。在装有 ARM64 Rust 目标的 Mac 上运行以下命令可明确指定 Apple 芯片版本。

```sh
sh scripts/bundle-macos.sh aarch64-apple-darwin
app=target/aarch64-apple-darwin/release/CirroPort.app
lipo -archs "$app/Contents/MacOS/cirroport"
codesign --verify --strict --verbose=2 "$app"
```

脚本在 Cargo 输出目录的 `dist` 子目录生成 ZIP，保留可执行权限。测试包使用本地临时签名，没有 Developer ID 发行签名或 Apple 公证。0.2.10 的 ARM64 包在 macOS 27.3 上原生构建。重新解压后通过了 `codesign --verify --deep --strict` 校验和离线示例启动测试。菜单栏、钥匙串和真实账号仍需手动联调。

### macOS 窗口回归测试

在已登录图形桌面的 Mac 上运行以下命令。测试会显示窗口并自动退出，无需网盘账号。

```sh
cargo run --locked -p cirroport --release --example macos_window
```

winit 会将 `NSWindow.contentView` 视为自己的输入视图。0.2.8-dev 用普通容器替换了它，导致切换指针时访问无效对象。玻璃层现在置于原视图内部、Slint 绘制层下方，跳过鼠标命中测试。回归测试检查视图身份保持不变，重复切换指针、浅深外观并请求调整窗口大小。

Slint 软件渲染器将预乘透明度写入像素。softbuffer 0.4.8 的 macOS 实现使用 `kCGImageAlphaNoneSkipFirst`，导致最终画面忽略该通道。平台桥只观察本窗口的绘制层，为相符的 BGRA 帧复用原始数据源并声明预乘透明度。升级 Slint 或 softbuffer 后需复测透明度、鼠标与窗口缩放。

主窗口使用 `NSVisualEffectView` 合成窗后背景，主题光色位于玻璃下方。macOS 26 起使用独立的 `NSGlassEffectView` 覆盖侧栏、搜索框、视图切换和账号按钮所在区域。Slint 按逻辑点传递位置和尺寸，宽度为零时移除玻璃。测试时还需检查浅深色切换、关闭侧栏、登录和设置页是否遗留玻璃轮廓，以及系统「降低透明度」和「减少动态效果」选项。

## 平台行为

| 平台 | 当前实现与验证要点 |
| --- | --- |
| Windows | Windows Composition 分别使用实时背景模糊和壁纸模糊来呈现 Acrylic 通透和 Mica 柔雾。系统材质不可用时回退到应用内渐变。速度显示在标题栏和通知区图标的悬停提示中。点击图标恢复窗口并打开传输浮窗。任务栏没有常驻的独立速度文字 |
| macOS | 运行时查找 NSGlassEffectView，在旧版或开启降低透明度时回退到 NSVisualEffectView。使用 NSStatusItem 显示速率。执行 `sh scripts/bundle-macos.sh` 生成带本地临时签名的应用，未经公证 |
| Linux | 使用 Slint 背景和系统目录选择器。未实现托盘，关闭窗口直接退出 |

启动时的主题跟随系统。选择主题、外观或材质后点击「保存设置」持久化。Windows 安装版配置位于 `%APPDATA%\CirroPort\preferences.json`，macOS 使用 `~/Library/Application Support/CirroPort/`，Linux 使用 `$XDG_CONFIG_HOME/CirroPort/` 或 `~/.config/CirroPort/`。偏好文件不含登录凭据。示例模式使用独立数据和临时偏好。

### Windows 窗口验证

主窗口保留原生拖动和缩放，标题栏由 Slint 绘制。单独的玻璃层不接收输入，也不占用任务栏。它和主窗口共用由主题尺寸和 DPI 算出的圆角。常规窗口外角为 20 个逻辑像素，面板圆角为 12 个逻辑像素，留白为 8 个逻辑像素。最大化时外角为直角。

运行调试版示例快照时，客户端还会核对 Windows 样式、标题栏点击区域、玻璃层位置和四角半径。检查实际合成效果时，在高对比背景上分别切换两种材质，核对以下行为。

- 圆角外的背景清晰可见，搜索框和窗口控制按钮完整，内侧留白连续。
- 拖动标题栏、调整四边大小、双击最大化再还原，玻璃层始终与窗口对齐。
- 点击搜索和账号菜单时窗口不会移动。最小化、收起到托盘或退出后，桌面上不应残留玻璃层。

## 账号与请求隔离

Slint 在主线程维护窗口。Tokio 负责网络访问，文件系统读取和密码计算使用阻塞任务线程。每个已连接账号对应独立的 `Arc<dyn Drive>`。切换账号或目录时先取消旧任务、清空可见行，再发起新请求。已经排队的旧响应会由请求标识拦截。翻页失败时保留原有行和游标。更改排序会作废旧游标，分栏预览使用独立请求。搜索和标签只过滤已载入的项目，避免后台自动读完整个网盘。

正常启动会锁定本机资料目录，防止多个实例同时写入断点。扫码和 Cookie 登录共用「在此设备上保持登录」开关，只有勾选的账号会连同活动账号标识写入系统凭据存储。Windows 安装版的凭证文件为 `%LOCALAPPDATA%\CirroPort\accounts.dpapi`，只使用当前用户的 DPAPI。Mac 通过 Security.framework 访问钥匙串，Linux 使用 `/usr/bin/secret-tool` 访问 Secret Service，安装后需要可用的桌面密钥环。系统凭据存储失败时给出提示，不回退到明文。关闭登录页或切换登录方式会终止对应轮询并清空输入。访问密码和可选 TOTP 用于锁定当前会话，重启后需要重新设置。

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
- 「分享」只在用户确认后提交所选路径、有效期和提取码。请求超时不自动重发。每个账号只保留本次登录中创建成功的记录，显示和复制的是百度返回的分享地址，下载签名和登录凭据不会写入分享链接。
- 预览只处理单选文件。本机先核对文件类型和大小。百度按需请求文件范围，校验响应长度和分段位置。文本最多读取开头 64 KiB，其余格式通过大小检查后完整读入内存。关闭时撤销当前读取并清空页面，旧请求的结果不能覆盖新文件。
- 图片限 16 MiB 和 16,777,216 像素，解码器设置 64 MiB 分配预算。按方向信息旋转，预览长边最多 2,048 像素。本机单选且详情栏展开时等待 250 毫秒，只尝试为不超过 4 MiB 的小图生成长边至多 384 像素的缩略图。浏览云端目录不预取图片。
- PDF 限 32 MiB。Windows 使用 Windows.Data.Pdf，macOS 使用 Core Graphics。Linux 通过管道调用可选的 `pdfinfo` 和 `pdftoppm`，缺少时提示安装 `poppler-utils`。文档在后台打开，按需渲染当前页，长边最多 2,048 像素。翻页无需再读本机或网盘源文件。
- Office 限 12 MiB。直接读取 DOCX、PPTX、XLSX 中的 XML，限制 ZIP 条目数、XML 体积和节点数，不提取附件、不加载外部资源、不执行宏或公式。按内部编号读取至多 64 张幻灯片或工作表，显示单元格原始值或缓存值。文字摘录最多 64 KiB、2,048 行。
- 离线示例的子目录含图片、DOCX、两页 PDF 和文本样本。回归时检查选择后双击、快速切换、缩放拖动、翻页和 Esc 关闭，特别是焦点之前位于输入框的情况。视频仍只打开文件详情，允许下载和分享。
- `cargo test --manifest-path backend/Cargo.toml --locked --lib preview::tests` 使用本机模拟服务检查预览来源和 HTTP 响应范围，不需要百度账号。

### Windows 内存对照

在 Windows x64 的优化构建中，使用 150% 缩放、默认窗口和测试账号数据。通过本机 HTTP 分段响应模拟下载 192 MiB 文件，目标速率约 25 MiB/s，使用应用的下载队列和磁盘写入逻辑。每轮比对文件内容，取三轮私有工作集中位数。这里没有计入真实登录、真实网盘网络和长时间使用产生的缓存。

| 场景 | 0.2.2-dev | 0.2.3-dev |
| --- | ---: | ---: |
| 下载页空闲 | 11.84 MiB | 10.50 MiB |
| 单个文件下载中 | 13.61 MiB | 12.18 MiB |

另用正式编译的示例文件页检查缩放影响。100% 下从 8.37 降至 7.04 MiB，150% 下从 12.27 降至 11.00 MiB。窗口尺寸和缩放会影响软件渲染所需的像素缓冲。程序内使用定稿 ICO 中的 256 像素图像。下载进度刷新只读取界面需要的字段，列表复用已有行，仅为当前可视范围及少量相邻任务创建控件。

新增预览后，在相同 Windows x64 环境下以 150% 缩放启动离线示例文件页，分别为两个版本启动 3 次，每次等待 2.2 秒后以 200 毫秒间隔采样 8 次。各轮私有工作集中位数再取中位数，0.2.6-dev 为 11.004 MiB，0.2.7-dev 为 10.996 MiB。两版空闲占用都约为 11 MiB。此处没有打开文件，预览时内存会随原图像素数和文档内容增加。

### Windows 单文件体积

本机 GNU x64 的 0.2.7-dev 可执行文件为 22.55 MiB，较 0.2.6-dev 的 21.83 MiB 增加 731 KiB。界面截图只存放在文档目录，不随客户端打包。

早期优化时，本机 GNU x64 发布构建由 22.22 MiB 缩减至 21.52 MiB。按链接映射统计，应用与生成的界面代码约 4.26 MiB，ICU 分词约 2.96 MiB，网盘引擎约 2.38 MiB，字体读取和排版相关模块约 2 MiB。其余包括 Slint、窗口与绘制、网络和 TLS、异步运行时、系统接口及其他数据。优化器会跨模块内联，模块数字只用于定位大项，不代表运行内存。

可在工作区生成本地链接映射，避免把绝对路径写进仓库。

```powershell
.\scripts\cargo-windows.cmd rustc --locked -p cirroport --release --bin cirroport -- -C link-arg=-Wl,-Map,target/cirroport.map
```

## 上传断点续传

从 0.2.12 起，上传记录位于当前桌面资料目录的 `uploads/baidu/<uid>/queue`。每个已入队文件独立保存原始选项、源文件属性、目标路径和百度上传会话。已确认分片的索引与服务端 MD5 进入 WAL。停止队列时取消请求并刷写进度，保留手动暂停和失败状态。已传完但尚未合并的任务继续合并，合并或秒传成功才清除记录。仍在扫描或未入队的文件不在恢复范围内。

使用临时目录和本地模拟服务运行恢复测试，检查分片重传范围、上传会话、同名策略和合并请求。

```sh
cargo test --locked -p cirroport-baidu upload::tests
cargo test --locked --manifest-path backend/Cargo.toml --lib desktop_upload_exit_and_cold_resume
```

## 更新签名

客户端仅读取 `yasingf/CirroPort` 的最新正式 Release。标签使用 `vX.Y.Z`，平台包名必须与 `desktop/src/update.rs` 匹配。每个 MSI 或 ZIP 都需要同名追加 `.sig` 的 64 字节分离签名。签名消息包含产品标识、完整文件名、字节数和内容的 SHA-256，编码见 `desktop/src/update/signature.rs`。缺少签名时客户端不会下载该包。安装前会再次验签。

发布密钥保存在签名机的 `%LOCALAPPDATA%\CirroPort-Signing\update-v1.dpapi`，仅由当前 Windows 用户通过 DPAPI 解密。仓库只存放 `desktop/assets/update.pub`。不要提交密钥、放入安装包、复制进便携版资料或上传到 CI。发布前确保保留该 Windows 用户的可恢复备份。只复制加密文件到另一台机器不能保证恢复。丢失签名密钥后，已安装的客户端需要手动安装包含新公钥的可信版本。

在持有密钥的 Windows 电脑上执行以下命令。使用 MinGW 时可将 `cargo` 替换为 `.\scripts\cargo-windows.cmd`。Mac 先用上方脚本生成最终 ZIP，再在签名机上签署该 ZIP。验签可在任意开发平台执行，仅需要公钥和同目录下的签名文件。

```powershell
pwsh -File scripts/package-windows.ps1 -SignUpdates
cargo run --locked -p cirroport --example sign_update -- sign target/dist/CirroPort-0.2.12-macos-arm64.zip
cargo run --locked -p cirroport --example sign_update -- verify target/dist/CirroPort-0.2.12-windows-x64-setup.msi target/dist/CirroPort-0.2.12-windows-x64-portable.zip target/dist/CirroPort-0.2.12-macos-arm64.zip
```

为独立项目创建新渠道时，先改好更新端点，在独立的 Windows 用户下构建签名工具。将原公钥文件移出工作区后，运行已构建的 `sign_update init` 初始化新密钥，再重新构建应用。工具会拒绝覆盖现有公钥或使用不匹配的密钥签名。所有系统签名、公证、打包操作均应在生成 `.sig` 前完成。最终包、各自的 `.sig` 和 SHA-256 清单放在同一 Release，全部复核后再发布。Ed25519 不能替代系统发行签名或 Apple 公证。

## 下一步联调

1. 使用专用测试账号和无敏感内容的样本验证百度容量、分享结果、各类文件预览和视频文件下载，再验证超过 100 项的排序与连续加载，检查切换账号后旧请求的处理。
2. 用小文件及多层文件夹验证百度下载、暂停、重试和完成文件校验。验证大文件中途重启、已手动暂停、临时文件缺失和多账号并行恢复。用专用的云端测试目录验证上传、同名策略和批量删除，仅删除本次创建的样本。
3. 分别接入备份、离线和已有分享转存流程，再扩展其他网盘的真实适配器。接入前在 [README](../README.md) 中标明预览范围。
