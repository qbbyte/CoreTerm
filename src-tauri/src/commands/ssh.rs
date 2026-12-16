//! SSH 连接与终端相关命令。

use tauri::{AppHandle, State};

use crate::adapters::tauri_sink::sink_of;
use crate::domain::localterm::{self, LocalState};
use crate::domain::sessionlog::SessionLogState;
use crate::domain::ssh::{self, ConnectOpts, ConnectResult, SshState};
use crate::error::AppResult;

/// 建立连接：返回会话 id、banner 与主机指纹；主机密钥未知/变更时返回结构化错误。
#[tauri::command]
pub async fn ssh_connect(
    app: AppHandle,
    state: State<'_, SshState>,
    logs: State<'_, SessionLogState>,
    opts: ConnectOpts,
) -> AppResult<ConnectResult> {
    ssh::connect(sink_of(&app), state.inner(), logs.inner(), opts).await
}

/// 把键盘输入写进 PTY。
///
/// 本地终端与 SSH 终端共用这一条命令：先按 SSH 会话查，查不到再交给本地表。
/// 前端因此不需要区分自己连的是哪一种 —— 标签、分屏、广播都只认会话 id。
#[tauri::command]
pub async fn pty_input(
    state: State<'_, SshState>,
    local: State<'_, LocalState>,
    id: String,
    data: String,
) -> AppResult<()> {
    if state.inner().sender(&id).is_some() {
        return ssh::write_input(state.inner(), &id, data).await;
    }
    localterm::write_input(local.inner(), &id, &data).await
}

/// 终端尺寸变化。
#[tauri::command]
pub async fn pty_resize(
    state: State<'_, SshState>,
    local: State<'_, LocalState>,
    id: String,
    cols: u32,
    rows: u32,
) -> AppResult<()> {
    if state.inner().sender(&id).is_some() {
        return ssh::resize(state.inner(), &id, cols, rows).await;
    }
    localterm::resize(local.inner(), &id, cols, rows).await
}

/// 主动断开并清理会话与 SFTP 通道；本地终端则关掉对应 shell。
#[tauri::command]
pub async fn ssh_disconnect(
    state: State<'_, SshState>,
    local: State<'_, LocalState>,
    id: String,
) -> AppResult<()> {
    if state.inner().sender(&id).is_some() {
        return ssh::disconnect(state.inner(), &id).await;
    }
    localterm::close(local.inner(), &id).await
}

/// 逐跳连接测试：不建立终端，只验证链路每一跳的连通与认证，返回各阶段结果。
#[tauri::command]
pub async fn ssh_probe(
    app: AppHandle,
    state: State<'_, SshState>,
    opts: ConnectOpts,
) -> AppResult<ssh::ProbeResult> {
    Ok(ssh::probe(state.inner(), sink_of(&app), opts).await)
}

/// 回答服务端的交互式认证提问（OTP / 2FA）。
///
/// `responses` 为 `null` 表示用户放弃输入：后端立刻把这次认证判为失败，
/// 不让 `ssh_connect` 一直挂在等待中。票据只能兑一次，重复提交会报错。
#[tauri::command]
pub fn ssh_auth_reply(
    state: State<'_, SshState>,
    request_id: String,
    responses: Option<Vec<String>>,
) -> AppResult<()> {
    state.answer_auth(&request_id, responses)
}
