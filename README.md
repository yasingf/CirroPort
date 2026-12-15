<p align="center">
  <img src="desktop/assets/cirroport.png" width="96" alt="CirroPort 云帆入港">
</p>

# CirroPort

一款用 Rust 和 Slint 开发的原生桌面网盘客户端。在同一个窗口浏览网盘和本机目录，查看文件详情与传输任务。界面与网盘引擎在同一进程内运行。仅在播放云端视频时临时打开本机播放地址。

**0.2.3-dev · 开发预览**　[更新记录](CHANGELOG.md) · [主分支提交](https://github.com/yasingf/CirroPort/commits/main/) · [三平台构建](https://github.com/yasingf/CirroPort/actions/workflows/desktop.yml) · [开发指南](docs/desktop.md)

![Windows 文件列表、批量操作和详情面板](docs/screenshots/windows-files.png)

截图取自客户端的离线示例模式。账号、容量、传输速度和任务均为演示数据。

| 外观设置 | 深色传输队列 |
| --- | --- |
| ![外观设置](docs/screenshots/appearance.png) | ![深色下载队列](docs/screenshots/downloads.png) |

[查看 macOS 三栏布局预览](docs/screenshots/macos-layout.png)　该图在 Windows 上渲染，只展示布局。系统材质需在 Mac 上验证。

## 当前可用范围

| 功能 | 进展 |
| --- | --- |
| 本地文件 | 选择目录、逐层浏览、搜索当前目录、查看属性、新建文件夹、打开所在目录 |
| 百度网盘 | 已接入扫码和 Cookie 登录、账号切换、账号容量查询与重试、分目录浏览、滚动加载和新建文件夹 |
| 夸克网盘、123云盘 | 可在示例模式分别浏览两组独立数据。暂未接入真实账号 |
| 文件操作 | 列表按名称、大小、修改日期排序，支持网格、三栏子目录预览、多选与反选、可收起的详情栏。云端搜索范围为当前目录已载入的文件 |
| 外观与访问 | 海青、松绿、岚蓝、陶釉四套主题，浅色、深色、跟随系统三种外观。可为本次会话设置访问密码和可选的 TOTP |
| 百度下载 | 选择文件或文件夹后点击「下载」，在弹窗里选择本次目录和同名文件处理方式。可查看进度、暂停、继续、重试。真实账号端到端下载仍需验证 |
| 百度分享 | 文件、文件夹和批量分享，支持指定有效期、随机或自定义提取码、复制链接和查看本次登录创建的链接 |
| 文件预览 | 本机和百度网盘的纯文本可在应用内查看，云端视频交给本机播放器按需读取 |
| 上传与自动备份 | 示例模式可体验上传、离线、转存分享和备份流程。真实上传、加密、删除、跨账号复制、代理和后台备份尚未接通 |

## 分享和预览

在百度网盘勾选文件或文件夹，点击底部「分享」。默认有效期为 7 天，可改为 1 天、30 天或永久。检查所选项和 4 位提取码后，点「创建链接」。**复制的链接已包含提取码**，拿到链接的人可访问分享内容。关闭弹窗后可在「上传与离线 → 转存与分享」再次复制。本次登录的记录只保存在内存，退出不会撤销已创建的分享。需要撤销时请使用百度网盘。

双击文件或选中后点击「预览文本」「播放视频」。

- 文本支持 TXT、Markdown、日志、CSV、JSON、代码和字幕等。显示开头至多 64 KiB、2,048 行，支持 UTF-8、带字节序标记的 UTF-16 和常见 GBK 文本。HTML 只显示源码。
- 视频支持 MP4、MKV、MOV、WebM 等容器。会尝试调用本机已有的播放器，也可复制播放地址到 VLC、PotPlayer 等支持网络流的播放器。播放期间请保持预览弹窗打开。没有活动连接两分钟后，地址自动失效。视频能否播放取决于网盘读取权限和播放器解码能力。

| 创建分享链接 | 文本预览 |
| --- | --- |
| ![提取码和分享有效期](docs/screenshots/share-dialog.png) | ![在客户端内阅读文本](docs/screenshots/text-preview.png) |

真实百度账号下的容量、分享、预览仍需联调。容量查询失败会显示原因，点击侧栏的「重试」重新查询。

## 下载文件

在百度网盘勾选一项或多项，点击详情栏或底部操作栏的「下载」。弹窗默认使用「设置 → 下载与上传」中的路径。点击「更改」打开系统目录选择器，确认后点「开始下载」。取消弹窗不会创建任务。弹窗里的目录和同名文件策略只对本次下载生效。

![下载目录和同名文件选项](docs/screenshots/download-dialog.png)

文件夹会按原有层级展开为文件任务。默认自动重命名，选择「覆盖」会替换同名文件。队列随账号切换，暂停和继续限当前会话，退出后无法恢复任务。首次使用建议先下载小文件验证。

正常启动时不会导入旧版账号。退出程序后需要重新登录。**访问密码只锁定当前会话**。选择「保存设置」可保留主题等偏好，部分任务参数仅供预览。示例模式下的修改不会写入个人设置。

## 快速体验

安装最新稳定版 Rust 和所在平台的编译工具。Windows 推荐 Visual Studio C++ 生成工具，macOS 使用 Xcode Command Line Tools。Ubuntu 所需的软件包见[构建工作流](.github/workflows/desktop.yml)。

```sh
git clone git@github.com:yasingf/CirroPort.git
cd CirroPort
cargo run --locked -p cirroport -- --demo
```

首次构建需要联网下载 Rust 依赖。已有代码的开发者可在仓库根目录直接运行最后一条命令。也可在应用首页点击「体验示例」，通过右上角账号菜单退出示例。

| 目的 | 在仓库根目录执行 |
| --- | --- |
| 正常启动 | `cargo run --locked -p cirroport` |
| 构建优化版 | `cargo build --locked --release -p cirroport` |
| 在 Mac 上生成本地应用包 | `sh scripts/bundle-macos.sh` |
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
