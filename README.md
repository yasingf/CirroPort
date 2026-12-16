<p align="center">
  <img src="desktop/assets/cirroport.png" width="96" alt="CirroPort 云帆入港">
</p>

# CirroPort

一款用 Rust 和 Slint 开发的原生桌面网盘客户端。在同一个窗口浏览网盘和本机目录，查看文件详情与传输任务。界面与网盘引擎在同一进程内运行。

**[下载 CirroPort 0.2.12](https://github.com/yasingf/CirroPort/releases/tag/v0.2.12)**　[更新记录](CHANGELOG.md) · [主分支提交](https://github.com/yasingf/CirroPort/commits/main/) · [三平台构建](https://github.com/yasingf/CirroPort/actions/workflows/desktop.yml) · [开发指南](docs/desktop.md)

![Windows 文件列表、批量操作和详情面板](docs/screenshots/windows-files.png)

截图取自客户端的离线示例模式。账号、容量、传输速度和任务均为演示数据。

| 外观设置 | 深色传输队列 |
| --- | --- |
| ![外观设置](docs/screenshots/appearance.png) | ![深色下载队列](docs/screenshots/downloads.png) |

| macOS 浅色 | macOS 深色 |
| --- | --- |
| ![Mac 浅色文件列表](docs/screenshots/macos-glass-light.png) | ![Mac 深色文件列表](docs/screenshots/macos-glass-dark.png) |

以上两张为 Apple 芯片 Mac 的示例窗口截图。macOS 26 及以上使用系统液态玻璃显示悬浮侧栏、搜索框、视图切换和账号按钮。窗口后方的颜色、系统外观和「降低透明度」设置都会影响实际观感。

[查看 macOS 三栏布局预览](docs/screenshots/macos-layout.png)　该图在 Windows 上渲染，只展示布局。实际玻璃效果取决于 macOS 版本与透明度设置。

## 下载安装

Windows 和 macOS 均可下载 0.2.12。第一次打开时可点击「体验示例」，无需登录即可查看界面和预览样例。Linux 暂需自行构建。

**升级提示**　0.2.10 和更早版本请手动安装一次。已使用 0.2.11 测试版的用户，可在「设置 → 网络与关于」检查更新。旧版未保存的上传任务需要重新添加。

| 平台 | 下载 | 用法 |
| --- | --- | --- |
| Windows x64 安装版 | [安装包 MSI](https://github.com/yasingf/CirroPort/releases/download/v0.2.12/CirroPort-0.2.12-windows-x64-setup.msi) | 为当前用户安装，从开始菜单启动。沿用以前普通桌面版的资料。可从系统设置卸载，保留设置、登录信息和下载文件 |
| Windows x64 便携版 | [便携包 ZIP](https://github.com/yasingf/CirroPort/releases/download/v0.2.12/CirroPort-0.2.12-windows-x64-portable.zip) | 解压到可写目录，运行 `CirroPort.exe`。偏好、加密登录信息和续传记录独立保存在程序旁的 `Data` 目录 |
| macOS Apple 芯片 | [应用 ZIP](https://github.com/yasingf/CirroPort/releases/download/v0.2.12/CirroPort-0.2.12-macos-arm64.zip) | 解压后将 `CirroPort.app` 拖入「应用程序」。目标为 macOS 11 及以上，已在 macOS 27.3 上验证启动和指针切换。采用本地临时签名，未经 Apple 公证 |

三个安装包分别提供 Ed25519 更新签名。三个文件的 [SHA-256 校验值](https://github.com/yasingf/CirroPort/releases/download/v0.2.12/CirroPort-0.2.12-SHA256SUMS.txt) 随版本一起发布。Windows 程序和安装包未使用发行证书签名。

升级便携版时先退出程序，保留原有 `Data` 目录和下载文件。Windows 登录信息由当前用户加密，换电脑或换用户后请重新登录。请勿分享自己的 `Data` 目录。下载文件仍保存在选择的下载位置。

## 当前可用范围

| 功能 | 进展 |
| --- | --- |
| 本地文件 | 选择目录、逐层浏览、搜索当前目录、查看属性、新建文件夹、打开所在目录 |
| 百度网盘 | 已接入扫码和 Cookie 登录、记住多个账号和上次所选账号、账号容量查询与重试、分目录浏览、滚动加载和新建文件夹 |
| 夸克网盘、123云盘 | 可在示例模式分别浏览两组独立数据。暂未接入真实账号 |
| 文件操作 | 列表按名称、大小、修改日期排序，支持网格、三栏子目录预览、多选与反选、可收起的详情栏。云端搜索范围为当前目录已载入的文件 |
| 外观与访问 | 海青、松绿、岚蓝、陶釉四套主题，浅色、深色、跟随系统三种外观。可为本次会话设置访问密码和可选的 TOTP |
| 百度下载 | 选择文件或文件夹后点击「下载」，在弹窗里选择本次目录和同名文件处理方式。可查看进度、暂停、继续、重试和跨重启续传。已用本机分段服务验证续传，真实网盘仍需联调 |
| 百度分享 | 文件、文件夹和批量分享，支持指定有效期、随机或自定义提取码、复制链接和查看本次登录创建的链接 |
| 文件预览 | 本地文件与百度网盘可预览图片、PDF、Office 文档文字和纯文本 |
| 百度上传 | 支持多文件、文件夹和秒传，上传队列可暂停、继续、重试和清除已完成项。退出后可按账号恢复未完成的上传 |
| 删除 | 勾选一项或多项再确认。百度网盘会提交云端删除请求，本地文件使用系统回收站 |
| 在线更新 | 启动时检查 GitHub 正式版，用户确认后下载。使用内置公钥验证更新包 |
| 其他功能 | 加密上传、离线下载、转存、跨账号复制、代理和自动备份尚未接入真实服务 |

## 上传和删除

在百度网盘打开目标目录，点「上传」选择文件或文件夹。也可在「本地文件」选中后点「上传到网盘」。确认账号和已有的网盘目录，选择自动重命名、智能去重或覆盖。默认自动重命名。上传文件夹会保留目录层级，同名文件夹会合并。子目录中的隐藏项、符号链接及受保护的账号资料会跳过。每批最多一万项。在「上传与离线 → 上传队列」查看进度。

**上传断点续传**　从 0.2.12 起，已入队的文件会保存进度。重启并验证原账号后，正在上传和排队的任务会自动继续。已暂停、失败或退出账号时暂停的任务需手动继续。仅重用百度已确认的完整分片，传到一半的分片会重传。仍在扫描或尚未入队的文件需重新添加。

请保留源文件和本机资料。源文件缺失、已修改或分片大小变化时不会沿用旧进度。百度上传会话失效时，请核对云端目录后重新添加文件。

删除文件夹会包含全部内容，云端删除也会影响同步设备。若百度返回的结果不明确，请先刷新网盘核对。若系统提示永久删除本地文件，请取消。Linux 需要安装提供 `gio trash` 的工具。

## 检查更新

可在「设置 → 网络与关于」关闭启动检查或手动检查。检查时仅向 GitHub 请求公开版本信息。示例模式不检查更新。Windows 安装版验签后可以启动安装向导。Windows 便携版和 macOS 版会打开已验证的 ZIP 所在目录，退出应用后手动替换。Linux 可打开发布页查看源码。

更新包随附 Ed25519 分离签名 `.sig`。客户端会拒绝缺少签名、内容被改动或版本与签名不符的包。此校验由 CirroPort 执行，Windows 仍可能提示未知发布者，macOS 仍可能提示应用未经公证。[打包与验签说明](docs/desktop.md#更新签名)

## 分享和预览

在百度网盘勾选文件或文件夹，点击底部「分享」。默认有效期为 7 天，可改为 1 天、30 天或永久。检查所选项和 4 位提取码后，点「创建链接」。**复制的链接已包含提取码**，拿到链接的人可访问分享内容。关闭弹窗后可在「上传与离线 → 转存与分享」再次复制。本次登录的记录只保存在内存，退出不会撤销已创建的分享。需要撤销时请使用百度网盘。[查看分享弹窗](docs/screenshots/share-dialog.png)

### 预览文件

双击文件，或单选后点击详情栏里的预览按钮。在「体验示例」中打开任一文件夹，就能试用图片、两页 PDF、DOCX 和文本预览。

| 类型 | 可以查看的内容 | 限制 |
| --- | --- | --- |
| 图片 | JPEG、PNG、WebP、BMP 和 GIF，动图显示首帧 | 16 MiB，最多 16,777,216 像素，长边不超过 16,384 像素 |
| PDF | 保留页面版式，逐页浏览和缩放 | 32 MiB，暂不支持需要密码的文件 |
| DOCX、PPTX、XLSX | Word 正文与表格文字、幻灯片文字、单元格内容 | 12 MiB，最多显示 64 KiB、2,048 行文字 |
| 纯文本 | TXT、Markdown、日志、CSV、JSON、代码、字幕等，HTML 显示源码 | 开头 64 KiB、2,048 行，支持 UTF-8、带字节序标记的 UTF-16 和常见 GBK 文本 |

图片和 PDF 可用滚轮或加减按钮缩放，放大后按住拖动。按 **← / →** 切换当前列表已载入的图片或翻页，按 **0** 恢复适应窗口，按 **Esc** 关闭。Linux 预览 PDF 需安装 `poppler-utils`。

Office 预览无需安装 Office。仅提取文字，省略原版式、插图和图表，单元格显示文件内保存的值。旧版 DOC、PPT、XLS 和结构过大的文档暂不支持。视频仍只显示文件详情。

**云端流量**　浏览目录或单选文件不会下载云端原图。主动打开图片、PDF 或 Office 文档时会在大小限制内读取整个文件到内存，翻页复用已读取的 PDF。预览不加入下载队列，也不会将原文件另存到磁盘。

| 图片预览 | PDF 翻页 |
| --- | --- |
| ![深色主题下的图片和缩放工具栏](docs/screenshots/image-preview.png) | ![查看两页 PDF 的第一页](docs/screenshots/pdf-preview.png) |
| **DOCX 正文与表格** | **文本预览** |
| ![文档的段落和表格文字](docs/screenshots/docx-preview.png) | ![在客户端内阅读文本](docs/screenshots/text-preview.png) |

真实百度账号下的容量、分享和文件预览仍需联调。容量查询失败会显示原因，点击侧栏的「重试」重新查询。

## 下载文件

在百度网盘勾选一项或多项，点击详情栏或底部操作栏的「下载」。弹窗默认使用「设置 → 下载与上传」中的路径。点击「更改」打开系统目录选择器，确认后点「开始下载」。取消弹窗不会创建任务。弹窗里的目录和同名文件策略只对本次下载生效。

![下载目录和同名文件选项](docs/screenshots/download-dialog.png)

文件夹会按原有层级展开为文件任务。默认自动重命名，选择「覆盖」会替换同名文件。首次使用建议先下载小文件验证。

### 保持登录与断点续传

**从 0.2.3-dev 或更早版本升级时，请先完成旧版的下载。** 旧版未保存断点，首次使用新版需要登录一次。

- 登录时默认勾选「在此设备上保持登录」，可取消勾选。Windows 使用当前用户的 DPAPI，macOS 使用钥匙串，Linux 需要 Secret Service 和 `secret-tool`。系统存储不可用时不会改存明文。百度使会话失效后需重新登录。
- 正常退出后重新打开，验证账号成功后，下载中和排队中的文件会自动继续。手动暂停或失败的任务等待「继续」或「重试」。网络暂时不可用时可在联网后手动继续。若开启了关闭窗口时最小化到托盘，请用「退出」结束进程。
- 「退出账号」会移除该账号的保存凭证并暂停其下载。重新登录同一账号后可手动继续。访问密码和 TOTP 仅锁定当前进程。示例模式不读取真实下载记录，不保存设置。
- 只有已加入队列的文件才有断点。文件夹仍在展开时请等准备完成再退出。请保留下载目录内的临时文件。临时文件缺失或长度不符时会从头开始，目标目录不可用或已有同名成品时会跳过恢复。已完成列表保留到清除或退出。

### 备份策略

在「系统设置 → 自动备份」点击数字即可输入，也可用加减按钮。快照保留默认 30 天，支持 1 到 9999 天。忽略规则用中文或英文逗号分隔，例如 `.git, target, *.tmp`。点击「保存设置」后重启仍保留。当前可编辑和预览规则，后台监听、上传和快照清理尚未启用。

## 快速体验

安装最新稳定版 Rust 和所在平台的编译工具。Windows 推荐 Visual Studio C++ 生成工具，macOS 使用 Xcode Command Line Tools。Ubuntu 所需的软件包见[构建工作流](.github/workflows/desktop.yml)。

```sh
git clone https://github.com/yasingf/CirroPort.git
cd CirroPort
cargo run --locked -p cirroport -- --demo
```

首次构建需要联网下载 Rust 依赖。已有代码的开发者可在仓库根目录直接运行最后一条命令。也可在应用首页点击「体验示例」，通过右上角账号菜单退出示例。

| 目的 | 在仓库根目录执行 |
| --- | --- |
| 正常启动 | `cargo run --locked -p cirroport` |
| 构建优化版 | `cargo build --locked --release -p cirroport` |
| 在 Windows 上打包 MSI 和便携 ZIP | `pwsh -File scripts/package-windows.ps1 -WixBin <WiX 3.14 的 bin 目录>` |
| 在 Mac 上打包 Apple 芯片版本 | `sh scripts/bundle-macos.sh aarch64-apple-darwin` |
| 查看近期变更 | `git log -5 --oneline --decorate` |
| 运行桌面工作区测试 | `cargo test --workspace --locked` |

默认构建输出在 `target/release/`。使用 Windows GNU 工具链和中文工作区时，可运行 `.\scripts\cargo-windows.cmd build --locked --release -p cirroport`，产物位于工作区的 `target/windows/release/`。Windows 11 版可在「设置 → 外观与通用」切换 Acrylic 通透和 Mica 柔雾，窗口和玻璃背景共用圆角，最大化后贴合工作区。标题栏和托盘提示显示速度，单击托盘图标可查看传输浮窗。macOS 端包含菜单栏入口与系统玻璃材质适配，Linux 使用应用内绘制的背景。各平台编译状态请查看上方构建记录。

## 参与开发

- [桌面端开发指南](docs/desktop.md) 介绍适配器、登录会话、平台差异和本地验证方法。
- [贡献指南](CONTRIBUTING.md) 说明提交约定、测试命令和敏感信息处理。
- [独立解密工具](decrypt-cli/) 保留用于读取既有加密文件的命令行工具。

## 来源与使用约定

CirroPort 是独立开发的第三方客户端。网盘引擎源自 [BaiduPCS-Rust](https://github.com/komorebiCarry/BaiduPCS-Rust)，感谢上游作者和贡献者。本项目仅供个人学习和研究，请勿用于商业用途。请遵守各网盘的使用协议，只操作有权访问的文件。

保留上游 [LICENSE](LICENSE) 中的 Apache License 2.0 及多账号附加条款，修改说明见 [NOTICE](NOTICE)。不同账号的任务和分片必须隔离，禁止用多个账号并行传输同一文件的不同分片。界面保留 [Slint 许可](https://www.slint.dev/legal/royalty-free/) 所需的归属信息。
