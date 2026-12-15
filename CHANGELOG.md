# 更新记录

## 0.2.0-dev · 开发中

- 改为纯桌面架构，移除浏览器界面、独立 HTTP 服务和容器部署流程。
- 网盘、传输与备份逻辑保留在 `cirroport-engine`。任务事件通过进程内通道分发。

## 0.1.0-dev · 桌面工程起点

- 项目更名为 CirroPort，建立 Rust + Slint 工作区。
- 接入百度网盘目录读取适配器，支持翻页、失败重试和账号切换后的请求隔离。
- 增加 Windows、macOS、Linux 的构建和离线测试工作流。

更早的功能记录可从[上游项目历史](https://github.com/komorebiCarry/BaiduPCS-Rust/commits/main/)和本仓库的 Git 历史查阅。
