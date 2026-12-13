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

pub mod credential;
pub mod forward;
pub mod batch;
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
