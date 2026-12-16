//! 系统凭据库相关命令。

use crate::domain::creds::{self, CredResult};
use crate::error::AppResult;

#[tauri::command]
pub fn cred_save(host: String, port: u16, user: String, password: String) -> AppResult<()> {
    creds::save(&host, port, &user, &password)
}

#[tauri::command]
pub fn cred_get(host: String, port: u16, user: String) -> CredResult {
    creds::get(&host, port, &user)
}

#[tauri::command]
pub fn cred_delete(host: String, port: u16, user: String) -> AppResult<()> {
    creds::delete(&host, port, &user)
}
