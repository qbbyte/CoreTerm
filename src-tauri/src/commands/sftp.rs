//! SFTP 目录与传输相关命令。

use tauri::{AppHandle, State};

use crate::adapters::tauri_sink::sink_of;
use crate::domain::ssh::sftp::{
    self, ConflictInfo, FileChunk, RemoteAttrs, RemoteEntry, SftpStatus, TransferOptions,
};
use crate::domain::ssh::SshState;
use crate::error::AppResult;

#[tauri::command]
pub fn sftp_status(state: State<'_, SshState>, id: String) -> SftpStatus {
    sftp::status(state.inner(), &id)
}

#[tauri::command]
pub async fn sftp_list(
    state: State<'_, SshState>,
    id: String,
    path: String,
) -> AppResult<Vec<RemoteEntry>> {
    sftp::list(state.inner(), &id, path).await
}

#[tauri::command]
pub async fn sftp_mkdir(state: State<'_, SshState>, id: String, path: String) -> AppResult<()> {
    sftp::mkdir(state.inner(), &id, path).await
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, SshState>,
    id: String,
    from: String,
    to: String,
) -> AppResult<()> {
    sftp::rename(state.inner(), &id, from, to).await
}

#[tauri::command]
pub async fn sftp_remove(
    state: State<'_, SshState>,
    id: String,
    path: String,
    dir: bool,
) -> AppResult<()> {
    sftp::remove(state.inner(), &id, path, dir).await
}

#[tauri::command]
pub async fn sftp_attrs(
    state: State<'_, SshState>,
    id: String,
    path: String,
) -> AppResult<RemoteAttrs> {
    sftp::attrs(state.inner(), &id, path).await
}

/// 权限 / 属主：传 `None` 的项不动，方便「只改权限」不触发服务端的改属主权限检查。
#[tauri::command]
pub async fn sftp_set_attrs(
    state: State<'_, SshState>,
    id: String,
    path: String,
    mode: Option<u32>,
    uid: Option<u32>,
    gid: Option<u32>,
) -> AppResult<RemoteAttrs> {
    sftp::set_attrs(state.inner(), &id, path, mode, uid, gid).await
}

/// 读取远端文本文件的一块用于预览（只读）。首块 `offset` 传 0，
/// 之后按上次返回的 `next` 继续取，直到 `eof`；`encoding` 首块传 null，
/// 后续带上首次判定结果，保证整份文件用同一套解码。
#[tauri::command]
pub async fn sftp_read_text(
    state: State<'_, SshState>,
    id: String,
    path: String,
    offset: u64,
    encoding: Option<String>,
) -> AppResult<FileChunk> {
    sftp::read_chunk(state.inner(), &id, path, offset, encoding).await
}

/// 上传前探测同名文件，返回双方大小、修改时间与目录标记。
#[tauri::command]
pub async fn sftp_check_conflict(
    state: State<'_, SshState>,
    id: String,
    local_paths: Vec<String>,
    remote_dir: String,
) -> AppResult<Vec<ConflictInfo>> {
    sftp::check_conflict(state.inner(), &id, local_paths, remote_dir).await
}

/// 用本机编辑器打开远端文件：先下载到临时目录，返回本地路径。
#[tauri::command]
pub async fn sftp_fetch_for_edit(
    state: State<'_, SshState>,
    id: String,
    path: String,
) -> AppResult<String> {
    sftp::fetch_for_edit(state.inner(), &id, path).await
}

/// 把本地改动回传远端（临时文件 + 原子替换）。
#[tauri::command]
pub async fn sftp_push_from_edit(
    state: State<'_, SshState>,
    id: String,
    path: String,
    local_path: String,
) -> AppResult<()> {
    sftp::push_from_edit(state.inner(), &id, path, local_path).await
}

/// 上传本地文件到远端目录，返回本批任务 id。
/// `skip_completed` 仅在失败重试 / 重启恢复时为 true；`verify` 开启后逐文件回读校验；
/// `rename_conflicts` 为 true 时同名目标自动改名为 `name (1).ext` 保留两者；
/// `sync_newer` 为 true 时同名目录做增量合并，远端不旧于本地的文件跳过。
#[tauri::command]
// 四个开关都是前端勾选项，拆成位标记反而让 invoke 参数不直观。
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub async fn sftp_upload(
    app: AppHandle,
    state: State<'_, SshState>,
    id: String,
    local_paths: Vec<String>,
    remote_dir: String,
    skip_completed: bool,
    verify: bool,
    rename_conflicts: bool,
    sync_newer: bool,
) -> AppResult<Vec<String>> {
    sftp::upload(
        sink_of(&app),
        state.inner(),
        &id,
        local_paths,
        remote_dir,
        TransferOptions {
            skip_completed,
            verify,
            rename_conflicts,
            sync_newer,
        },
    )
}

/// 下载远端文件到本地目录，返回本批任务 id。
#[tauri::command]
pub async fn sftp_download(
    app: AppHandle,
    state: State<'_, SshState>,
    id: String,
    remote_paths: Vec<String>,
    local_dir: String,
    skip_completed: bool,
    verify: bool,
) -> AppResult<Vec<String>> {
    sftp::download(
        sink_of(&app),
        state.inner(),
        &id,
        remote_paths,
        local_dir,
        TransferOptions {
            skip_completed,
            verify,
            rename_conflicts: false,
            sync_newer: false,
        },
    )
}

#[tauri::command]
pub fn transfer_cancel(tid: String) -> AppResult<()> {
    sftp::cancel(&tid)
}

/// 暂停 / 继续：任务保持打开的文件与临时文件，原地等待恢复。
#[tauri::command]
pub fn transfer_pause(tid: String, paused: bool) -> AppResult<()> {
    sftp::set_paused(&tid, paused)
}

/// 设置全局限速（字节/秒，0 = 不限速）。
#[tauri::command]
pub fn transfer_set_limit(bytes_per_sec: u64) {
    sftp::set_limit(bytes_per_sec);
}

/// 设置单个任务的独立限速（字节/秒，0 = 跟随全局）。
#[tauri::command]
pub fn transfer_set_task_limit(tid: String, bytes_per_sec: u64) -> AppResult<()> {
    sftp::set_task_limit(&tid, bytes_per_sec)
}
