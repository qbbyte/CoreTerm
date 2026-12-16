//! SSH 密钥相关命令：列表、生成、查看公钥、部署到远端。
//!
//! 密钥生成（ed25519 密钥对 + 落盘）与凭据库读写都是阻塞操作，统一走
//! `blocking` 线程池；真正走网络的 `ssh_key_deploy` 本身就是 async。

use tauri::State;

use crate::domain::creds::{self, CredResult};
use crate::domain::ssh::SshState;
use crate::domain::sshkeys::{self, SshKeyInfo};
use crate::error::AppResult;

use super::blocking;

/// 列出应用密钥目录下的私钥。
#[tauri::command]
pub async fn ssh_key_list() -> AppResult<Vec<SshKeyInfo>> {
    blocking(sshkeys::list).await
}

/// 生成一把 ed25519 密钥（`name` 为空时用 `id_ed25519`）。
#[tauri::command]
pub async fn ssh_key_generate(name: String) -> AppResult<SshKeyInfo> {
    blocking(move || sshkeys::generate(&name)).await
}

/// 读取任意私钥 / 公钥文件的公钥与指纹。
#[tauri::command]
pub async fn ssh_key_inspect(path: String) -> AppResult<SshKeyInfo> {
    blocking(move || sshkeys::inspect(&path)).await
}

/// 删除应用密钥目录里的一把密钥，返回剩余列表。
#[tauri::command]
pub async fn ssh_key_delete(name: String) -> AppResult<Vec<SshKeyInfo>> {
    blocking(move || sshkeys::delete(&name)).await
}

/// 重命名应用密钥目录里的一把密钥，返回剩余列表。
#[tauri::command]
pub async fn ssh_key_rename(from: String, to: String) -> AppResult<Vec<SshKeyInfo>> {
    blocking(move || sshkeys::rename(&from, &to)).await
}

/// 把公钥部署到某条已连接会话的远端 `authorized_keys`。
#[tauri::command]
pub async fn ssh_key_deploy(
    state: State<'_, SshState>,
    session_id: String,
    key_path: String,
) -> AppResult<String> {
    sshkeys::deploy(state.inner(), &session_id, &key_path).await
}

/// 记住私钥口令（按私钥文件路径存进系统凭据库）。
#[tauri::command]
pub async fn key_pass_save(key_path: String, passphrase: String) -> AppResult<()> {
    blocking(move || creds::save_passphrase(&key_path, &passphrase)).await
}

/// 读取私钥口令；没存过时 `found = false`。
#[tauri::command]
pub async fn key_pass_get(key_path: String) -> CredResult {
    blocking(move || Ok(creds::get_passphrase(&key_path)))
        .await
        .unwrap_or(CredResult {
            password: String::new(),
            found: false,
        })
}

/// 忘掉私钥口令。
#[tauri::command]
pub async fn key_pass_delete(key_path: String) -> AppResult<()> {
    blocking(move || creds::delete_passphrase(&key_path)).await
}
