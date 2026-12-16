//! 适配层：把领域层的端口接到宿主运行时上。
//!
//! 目前只有 Tauri 一种宿主；将来要加 CLI 或 TUI 时，在这里补一个实现即可。

pub mod desktop;
pub mod tauri_sink;
