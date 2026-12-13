//! 会话日志命令：结束记录、查日志目录。
//!
//! 开始记录不在这儿：日志文件由 `ssh_connect` / `local_open` 在建立 PTY 时
//! 一并开好，否则登录 banner 与首个提示符会漏在文件之外。

use tauri::State;

use crate::domain::sessionlog::{self, SessionLogState};

/// 结束记录。会话自己退出时后端也会在 `pty:exit` 上兜底收尾，这里主要给
/// 「断开前主动收尾」用；重复调用只是查不到条目，不算错。
#[tauri::command]
pub fn session_log_stop(state: State<'_, SessionLogState>, id: String) {
    sessionlog::stop(state.inner(), &id);
}

/// 日志目录（设置面板展示、复制路径）。
#[tauri::command]
pub fn session_logs_dir() -> String {
    sessionlog::dir_string()
}
