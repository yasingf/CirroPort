# 参与 CirroPort

从 [CirroPort](https://github.com/yasingf/CirroPort) 的最新主分支创建独立开发分支。保持每次提交可单独审阅，提交信息采用 Conventional Commits。功能变化同步更新 README 和 CHANGELOG。

## 提交前验证

```sh
cargo fmt -p cirroport -p cirroport-baidu -p cirroport-core -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings
cargo test --manifest-path backend/Cargo.toml --lib --locked -- access:: notification:: runtime::dispatch::
cargo check --manifest-path decrypt-cli/Cargo.toml --locked
```

针对改动补充测试。桌面端测试使用临时数据和无界面后端。测试不应读取真实账号、触发对外分享或修改个人文件。不要提交密钥、Cookie、授权二维码、账号配置、签名链接或个人目录路径。

## 分层约定

通用浏览状态在 `crates/core`，特定网盘协议放在各自的适配器。界面只接收必要的显示数据。后台任务绑定创建它的账号，切换账号后必须忽略已过期的回调。平台专用行为需有条件编译和清晰的降级方案。
