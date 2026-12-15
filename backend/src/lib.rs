//! CirroPort engine, derived from BaiduPCS-Rust.

/// Display name shared by notifications and new TOTP enrollments.
pub const PRODUCT_NAME: &str = "CirroPort";

// 认证模块
pub mod auth;

// 配置管理模块
pub mod config;

// 进程内事件与任务运行时
pub mod runtime;

// 签名算法模块
pub mod sign;

// 网盘API模块
pub mod netdisk;

// 下载引擎模块
pub mod downloader;

// 上传引擎模块
pub mod uploader;

// 本地文件系统浏览模块
pub mod filesystem;

// 转存模块
pub mod transfer;

// 🔥 公共模块（CDN刷新检测机制等）
pub mod common;

// 🔥 任务持久化模块
pub mod persistence;

// 🔥 日志系统模块
pub mod logging;

// 🔥 自动备份模块
pub mod autobackup;

// 🔥 加密模块（通用）
pub mod encryption;

// 🔥 任务槽池模块（下载和上传共用）
pub mod task_slot_pool;

// 桌面访问认证
pub mod access;

// 🔥 分享同步模块（订阅第三方分享并持续同步）
pub mod share_sync;

// 跨账号复制 / 移动（临时私密分享 + 转存 + 撤销分享）
pub mod cross_account;

// 消息通知（Gotify / 通用 Webhook）
pub mod notification;

// 导出常用类型
pub use auth::{LoginRequest, LoginResponse, QRCode, QRCodeStatus, UserAuth};
pub use config::AppConfig;
pub use downloader::{DownloadManager, DownloadTask, TaskStatus};
pub use netdisk::{FileItem, NetdiskClient};
pub use runtime::AppState;
pub use sign::{generate_devuid, LocateSign};
pub use uploader::{
    PcsServerHealthManager, RapidUploadChecker, RapidUploadHash, UploadEngine, UploadManager,
    UploadTask, UploadTaskStatus,
};

// 导出转存相关类型
pub use transfer::{
    ShareLink, SharePageInfo, SharedFileInfo, TransferError, TransferManager, TransferResult,
    TransferStatus, TransferTask,
};

// 🔥 导出CDN刷新相关类型
pub use common::{
    ProxyConfig, ProxyType, RefreshCoordinator, RefreshCoordinatorConfig, SpeedAnomalyConfig,
    SpeedAnomalyDetector, StagnationConfig, ThreadStagnationDetector,
};

// 🔥 导出持久化相关类型
pub use config::PersistenceConfig;
pub use persistence::{TaskMetadata, TaskPersistenceInfo, TaskType, WalRecord};

// 🔥 导出任务槽池相关类型
pub use task_slot_pool::{
    SlotTouchThrottler, TaskPriority, TaskSlot, TaskSlotPool, TaskSlotType, CLEANUP_INTERVAL,
    STALE_RELEASE_THRESHOLD, STALE_WARNING_THRESHOLD,
};
