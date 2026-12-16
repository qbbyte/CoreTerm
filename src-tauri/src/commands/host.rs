//! `known_hosts` 相关命令：路径查询与移除单条记录。

use tauri::State;

use crate::domain::ssh::{self, SshState};
use crate::error::AppResult;

/// `known_hosts` 文件路径，设置面板里展示给用户。
#[tauri::command]
pub fn known_hosts_path(state: State<'_, SshState>) -> String {
    ssh::known_hosts_path_of(state.inner())
}

/// 移除某主机的旧指纹，用于指纹变更后重新信任。
#[tauri::command]
pub fn forget_host(state: State<'_, SshState>, host: String, port: u16) -> AppResult<()> {
    ssh::forget_host(state.inner(), &host, port)
}
