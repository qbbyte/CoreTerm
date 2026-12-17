//! Tauri 命令层：只负责参数解包、调用领域层、把错误原样转给前端。
//!
//! 依赖方向是单向的：
//!
//! ```text
//! commands/ ──> domain/ ──> events::EventSink（端口）
//!     └──────> adapters::tauri_sink（端口的 Tauri 实现）
//! ```
//!
//! 领域层不认识 Tauri，`AppHandle` 只出现在命令层与 `adapters` 里。

pub mod batch;
pub mod checkup;
pub mod credential;
pub mod desktop;
pub mod docker;
pub mod firewall;
pub mod forward;
pub mod host;
pub mod key;
pub mod local_fs;
pub mod localterm;
pub mod logtail;
pub mod osprobe;
pub mod ports;
pub mod session;
pub mod sessionlog;
pub mod sftp;
pub mod ssh;
pub mod sysmon;

use crate::error::{AppError, AppResult};

/// 把阻塞的同步逻辑（文件读写、凭据库调用、密钥生成）丢到 Tokio 的
/// blocking 线程池，命令本身只 `await` 结果。
///
/// 同步的 `#[tauri::command]` 跑在主线程上，会卡住界面；写成 `async` 却直接
/// 做阻塞 IO，又会占住异步运行时的工作线程。`spawn_blocking` 两头都不占。
pub(crate) async fn blocking<T, F>(f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::other(format!("后台任务执行失败：{e}")))?
}
