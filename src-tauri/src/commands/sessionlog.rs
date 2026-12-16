//! 会话日志命令：结束记录、查日志目录、统计 / 清理 / 打开目录。
//!
//! 开始记录不在这儿：日志文件由 `ssh_connect` / `local_open` 在建立 PTY 时
//! 一并开好，否则登录 banner 与首个提示符会漏在文件之外。
//!
//! 这些命令都是同步 `fn`：只扫 / 删应用数据目录下的几十上百个 `.log`，
//! 耗时在毫秒级，比丢给 blocking 线程池再等一次调度的开销还小。

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::domain::sessionlog::{self, LogStats, SessionLogState};
use crate::error::{AppError, AppResult};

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

/// 日志目录当前的文件数与总字节数。
#[tauri::command]
pub fn session_logs_stats() -> LogStats {
    sessionlog::stats()
}

/// 按「最多保留 `keep` 份」清理旧日志，返回删掉的份数。
///
/// `keep == 0` 表示不限制；正在录制的文件永远不删，由后端判定，前端传什么都不影响。
#[tauri::command]
pub fn session_logs_prune(state: State<'_, SessionLogState>, keep: usize) -> u32 {
    sessionlog::prune(state.inner(), keep)
}

/// 清空全部历史日志（正在录制的除外），返回删掉的份数。
#[tauri::command]
pub fn session_logs_clear(state: State<'_, SessionLogState>) -> u32 {
    sessionlog::clear(state.inner())
}

/// 在系统文件管理器里打开日志目录；目录还不存在时先建出来。
#[tauri::command]
pub fn session_logs_open(app: AppHandle) -> AppResult<()> {
    let dir = sessionlog::logs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| AppError::other(format!("创建日志目录失败：{e}")))?;
    app.opener()
        .open_path(dir.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| AppError::other(format!("打开日志目录失败：{e}")))
}
