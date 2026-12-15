# 桌面端工程

| 位置 | 职责 |
| --- | --- |
| `desktop/ui` | Slint 原生窗口和控件 |
| `desktop/src` | 界面事件、模型更新和后台任务 |
| `crates/core` | 不依赖界面框架的目录、条目、游标和请求状态 |
| `crates/baidu` | 将百度网盘目录页映射为统一的网盘接口 |
| `backend` | 进程内 Rust 引擎。包含认证、文件、传输、备份、加密和本地通知通道 |
| `decrypt-cli` | 独立解密工具 |

## 构建

Slint 1.19.1 要求 Rust 1.95 或以上。建议使用最新稳定版。在仓库根目录运行 `cargo run --locked -p cirroport`。MinGW 链接器无法处理中文工作目录时，可在当前 PowerShell 会话设置 `$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'CirroPort-build'`。

桌面工作区、引擎库和独立解密工具各自维护锁文件。更新引擎依赖时同时检查根目录和引擎目录的锁文件。测试命令见 [贡献指南](../CONTRIBUTING.md)。

## 账号与请求隔离

每个已连接账号对应独立的 `Arc<dyn Drive>`。切换账号或目录时先取消旧工作、清空可见行，再建立新请求。即使旧任务的响应已经排队，过期标识也会阻止它覆盖新目录。翻页失败后保留已有行和游标。

新增网盘时独立实现 `Drive`。目录标识和翻页游标由适配器解释。凭证、带签名的链接和原始网络异常不能进入列表模型或可见错误信息。所有多账号功能都必须遵循 [LICENSE](../LICENSE) 中的隔离要求。
