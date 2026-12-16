//! 会话配置的读写命令。
//!
//! 涉及磁盘读写的命令统一走 `blocking` 线程池：读写 `sessions.json`、扫一遍
//! `~/.ssh/config` 都是同步 IO，不该占着主线程或异步运行时的工作线程。

use crate::domain::sessions::{self, SessionMeta};
use crate::domain::ssh_config::{self, ScanResult};
use crate::error::AppResult;

use super::blocking;

/// 读取全部会话。
#[tauri::command]
pub async fn sessions_list() -> AppResult<Vec<SessionMeta>> {
    blocking(sessions::list).await
}

/// 新增或更新会话，返回写入后的完整列表。
#[tauri::command]
pub async fn session_upsert(meta: SessionMeta) -> AppResult<Vec<SessionMeta>> {
    blocking(move || sessions::upsert(meta)).await
}

/// 删除会话，返回剩余列表。
#[tauri::command]
pub async fn session_delete(id: String) -> AppResult<Vec<SessionMeta>> {
    blocking(move || sessions::delete(&id)).await
}

/// 会话文件路径，设置面板里展示给用户。
///
/// 纯字符串拼接，不碰磁盘，保持同步即可。
#[tauri::command]
pub fn sessions_path() -> String {
    sessions::file_path_string()
}

/// 扫描 `~/.ssh/config`，返回可导入的主机候选与解析警告。
///
/// 只读不写：真正的写入由前端逐条走 `session_upsert`，用户可以只勾选一部分。
#[tauri::command]
pub async fn ssh_config_scan() -> ScanResult {
    blocking(|| Ok(ssh_config::scan()))
        .await
        .unwrap_or_else(|e| ScanResult {
            hosts: Vec::new(),
            warnings: vec![e.to_string()],
            path: String::new(),
        })
}
