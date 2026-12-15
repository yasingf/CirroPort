<p align="center">
  <img src="desktop/assets/cirroport.png" width="96" alt="CirroPort 云帆入港">
</p>

# CirroPort

一款用 Rust 和 Slint 开发的原生桌面网盘客户端。在同一个窗口浏览网盘和本机目录，查看文件详情与传输任务。界面与网盘引擎运行在同一进程，无需启动本地服务。

**0.2.0-dev · 开发预览**　[更新记录](CHANGELOG.md) · [主分支提交](https://github.com/yasingf/CirroPort/commits/main/) · [三平台构建](https://github.com/yasingf/CirroPort/actions/workflows/desktop.yml) · [开发指南](docs/desktop.md)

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
| 百度网盘 | 已接入扫码和 Cookie 登录、账号切换、容量、分目录浏览、翻页和新建文件夹。尚待真实账号端到端验证 |
| 夸克网盘、123云盘 | 可在示例模式分别浏览两组独立数据。暂未接入真实账号 |
| 文件操作 | 列表、网格、分栏、多选与反选、可收起的详情栏。云端搜索范围为当前目录已载入的文件 |
| 外观与访问 | 海青、松绿、岚蓝、陶釉四套主题，浅色、深色、跟随系统三种外观。可为本次会话设置访问密码和可选的 TOTP |
| 传输与自动备份 | 示例模式可体验下载、上传、离线、转存分享和备份流程。真实传输、加密、删除、跨账号复制、代理和后台备份尚未接通 |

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

默认构建输出在 `target/release/`。Windows 端使用标题栏和托盘提示显示速度，单击托盘图标可查看传输浮窗。macOS 端包含菜单栏入口与系统玻璃材质适配，Linux 使用应用内绘制的背景。各平台编译状态请查看上方构建记录。

## 参与开发

- [桌面端开发指南](docs/desktop.md) 介绍适配器、登录会话、平台差异和本地验证方法。
- [贡献指南](CONTRIBUTING.md) 说明提交约定、测试命令和敏感信息处理。
- [独立解密工具](decrypt-cli/) 保留用于读取既有加密文件的命令行工具。

## 来源与使用约定

CirroPort 是独立开发的第三方客户端。网盘引擎源自 [BaiduPCS-Rust](https://github.com/komorebiCarry/BaiduPCS-Rust)，感谢上游作者和贡献者。本项目仅供个人学习和研究，请勿用于商业用途。请遵守各网盘的使用协议，只操作有权访问的文件。

保留上游 [LICENSE](LICENSE) 中的 Apache License 2.0 及多账号附加条款，修改说明见 [NOTICE](NOTICE)。不同账号的任务和分片必须隔离，禁止用多个账号并行传输同一文件的不同分片。界面保留 [Slint 许可](https://www.slint.dev/legal/royalty-free/) 所需的归属信息。
