# CirroPort

轻量的跨平台网盘桌面客户端。界面使用 Slint，网盘请求、目录浏览和任务管理由 Rust 在同一进程内完成。目标平台为 Windows、macOS 和 Linux。

> **开发中**　桌面端独立版本为 `0.2.0-dev`。原有网盘引擎的版本号不代表桌面端的完成程度。当前进度见 [更新记录](CHANGELOG.md)。

## 从源码运行

安装最新稳定版 Rust 和平台编译工具。Windows 推荐 Visual Studio C++ 生成工具，macOS 使用 Xcode Command Line Tools，Ubuntu 依赖见 [构建工作流](.github/workflows/desktop.yml)。

```sh
cargo run --locked -p cirroport
cargo build --release --locked -p cirroport
```

首次运行需要联网下载 Rust 依赖。默认可执行文件位于 `target/release/`。启动时无需单独运行服务，也不会自动读取旧版账号。

## 参与开发

- [桌面端开发指南](docs/desktop.md) 介绍界面、账号、网盘适配器和任务引擎的边界。
- [贡献指南](CONTRIBUTING.md) 包含验证命令及提交约定。
- [独立解密工具](decrypt-cli/) 保留原有加密文件兼容能力。

## 来源和使用约定

CirroPort 是独立开发的第三方客户端，网盘引擎源自 [BaiduPCS-Rust](https://github.com/komorebiCarry/BaiduPCS-Rust)，感谢上游作者和贡献者。项目仅供个人学习和研究，请勿用于商业用途。请遵守各网盘的使用协议，只操作有权访问的文件。

保留上游 [LICENSE](LICENSE) 中的 Apache License 2.0 及多账号附加条款，修改说明见 [NOTICE](NOTICE)。不同账号的任务和分片必须隔离，禁止用多个账号并行传输同一文件的不同分片。Slint 归属按 [Slint 许可](https://www.slint.dev/legal/royalty-free/) 保留。
