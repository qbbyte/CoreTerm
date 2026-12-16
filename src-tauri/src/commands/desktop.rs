//! 桌面壳命令：同步托盘/通知偏好，以及让后端发系统通知。

use tauri::{AppHandle, State};

use crate::adapters::desktop::{self, DesktopState};
use crate::error::{AppError, AppResult};

/// 前端启动与改设置时同步偏好；关闭事件在 Rust 侧需要立即读到最新值。
#[tauri::command]
pub fn desktop_sync_prefs(
    state: State<'_, DesktopState>,
    close_to_tray: bool,
    notify_transfers: bool,
) {
    state.set(close_to_tray, notify_transfers);
}

/// 发系统通知。调用插件失败（例如系统通知权限被关）原样报错，前端忽略即可。
#[tauri::command]
pub fn notify_transfer(
    app: AppHandle,
    state: State<'_, DesktopState>,
    title: String,
    body: String,
) -> AppResult<()> {
    // 前端已过滤一次；后端再兜一层，避免竞态下设置刚关仍弹旧通知
    if !state.notify_transfers() {
        return Ok(());
    }
    desktop::notify(&app, &title, &body).map_err(AppError::other)
}
