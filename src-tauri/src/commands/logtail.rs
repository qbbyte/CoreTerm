//! 服务器日志跟读命令：开一条 `tail -F` / `journalctl -f` 通道，输出走事件。

use tauri::{AppHandle, State};

use crate::adapters::tauri_sink::sink_of;
use crate::domain::logtail::{self, LogTailState, TailMode};
use crate::domain::ssh::SshState;
use crate::error::{AppError, AppResult};

/// 开始跟读。`mode` 取 `file` / `journal` / `container`；同一个会话重复调用会先停掉上一条。
#[tauri::command]
pub async fn log_tail_start(
    app: AppHandle,
    state: State<'_, SshState>,
    tails: State<'_, LogTailState>,
    id: String,
    target: String,
    mode: String,
    lines: u32,
) -> AppResult<()> {
    let mode = match mode.as_str() {
        "file" => TailMode::File,
        "journal" => TailMode::Journal,
        "container" => TailMode::Container,
        other => return Err(AppError::other(format!("未知的日志来源：{other}"))),
    };
    logtail::start(
        state.inner(),
        tails.inner(),
        sink_of(&app),
        &id,
        &target,
        mode,
        lines,
    )
}

/// 停止跟读。没在跑也算成功，前端不必先查状态。
#[tauri::command]
pub async fn log_tail_stop(tails: State<'_, LogTailState>, id: String) -> AppResult<()> {
    tails.stop(&id);
    Ok(())
}
