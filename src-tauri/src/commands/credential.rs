//! 系统凭据库相关命令。
//!
//! keyring 调用在 Windows 上走 Credential Manager、在 Linux 上走 Secret Service
//! D-Bus，偶发几十到几百毫秒的阻塞；统一放到 blocking 线程池，不阻塞主线程。

use crate::domain::creds::{self, CredResult};
use crate::error::AppResult;

use super::blocking;

#[tauri::command]
pub async fn cred_save(host: String, port: u16, user: String, password: String) -> AppResult<()> {
    blocking(move || creds::save(&host, port, &user, &password)).await
}

#[tauri::command]
pub async fn cred_get(host: String, port: u16, user: String) -> CredResult {
    blocking(move || Ok(creds::get(&host, port, &user)))
        .await
        .unwrap_or(CredResult {
            password: String::new(),
            found: false,
        })
}

#[tauri::command]
pub async fn cred_delete(host: String, port: u16, user: String) -> AppResult<()> {
    blocking(move || creds::delete(&host, port, &user)).await
}
