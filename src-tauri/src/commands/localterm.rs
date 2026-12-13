//! 本地终端命令：探测可用的 shell、起一个本地会话。

use tauri::State;

use crate::adapters::tauri_sink::sink_of;
use crate::domain::localterm::{self, LocalOpts, LocalState, OpenResult, ShellOption};
use crate::domain::sessionlog::SessionLogState;
use crate::error::AppResult;

/// 列出本机可用的 shell（Windows 含 WSL 发行版）。
///
/// 探测要起子进程（`wsl.exe -l -q`），放进 blocking 线程，别卡住命令通道。
#[tauri::command]
pub async fn local_shells() -> AppResult<Vec<ShellOption>> {
    tokio::task::spawn_blocking(localterm::probe)
        .await
        .map_err(|e| crate::error::AppError::other(format!("探测本机 shell 失败：{e}")))
}

/// 起一个本地终端，返回会话 id。输出走与 SSH 相同的 `pty:data` / `pty:exit`。
#[tauri::command]
pub fn local_open(
    app: tauri::AppHandle,
    state: State<'_, LocalState>,
    logs: State<'_, SessionLogState>,
    opts: LocalOpts,
) -> AppResult<OpenResult> {
    localterm::open(sink_of(&app), logs.inner(), state.inner(), opts)
}
