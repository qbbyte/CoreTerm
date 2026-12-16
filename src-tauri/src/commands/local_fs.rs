//! 本地文件系统命令：拖拽上传前取文件名与大小、导出终端日志。
//!
//! 这些命令统一标成 `async` + `spawn_blocking`：同步的 `#[tauri::command]`
//! 会在主线程（WebView 的 IPC 回调）上执行，列一个几万条目的目录或读写一个
//! 大文件就能把界面顶住。返回值里的错误统一转成 `String`（前端只展示文案）。

use crate::domain::localfs::{self, LocalEntry, LocalFileInfo};
use crate::error::AppError;

use super::blocking;

#[tauri::command]
pub async fn local_stat(paths: Vec<String>) -> Vec<LocalFileInfo> {
    blocking(move || Ok(localfs::stat(paths)))
        .await
        .unwrap_or_default()
}

/// 列出本地目录，供 SFTP 双栏的「本机」侧浏览。
#[tauri::command]
pub async fn local_list_dir(path: String) -> Result<Vec<LocalEntry>, String> {
    blocking(move || localfs::list_dir(&path).map_err(AppError::from))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn local_write_text(path: String, text: String) -> Result<(), String> {
    blocking(move || localfs::write_text(&path, &text).map_err(AppError::from))
        .await
        .map_err(|e| e.to_string())
}

/// 读本地文本（导入会话包）。同样只接受绝对路径。
#[tauri::command]
pub async fn local_read_text(path: String) -> Result<String, String> {
    blocking(move || localfs::read_text(&path).map_err(AppError::from))
        .await
        .map_err(|e| e.to_string())
}
