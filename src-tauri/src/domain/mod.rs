//! 领域层：SSH 会话、SFTP 传输、会话配置、凭据、本地文件系统。
//!
//! 这一层不认识 Tauri：外部世界只通过 `crate::events::EventSink` 端口与它交互，
//! 因此可以脱离应用运行时单独编译与测试。

pub mod checkup;
pub mod creds;
pub mod docker;
pub mod firewall;
pub mod localfs;
pub mod localterm;
pub mod logtail;
pub mod osprobe;
pub mod ports;
pub mod sessionlog;
pub mod sessions;
pub mod ssh;
pub mod ssh_config;
pub mod sshkeys;
pub mod sysmon;
