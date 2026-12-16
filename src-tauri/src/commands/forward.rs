//! 端口转发命令：开始监听、停止、列出当前会话的转发。

use tauri::State;

use crate::domain::ssh::forward::{self, ForwardRule};
use crate::domain::ssh::SshState;
use crate::error::AppResult;

/// 开始一条转发（本地 `-L` 或动态 `-D`），返回补全了 id 的规则。
#[tauri::command]
pub async fn forward_start(
    state: State<'_, SshState>,
    id: String,
    rule: ForwardRule,
) -> AppResult<ForwardRule> {
    forward::start(state.inner(), &id, rule).await
}

/// 停止指定转发，监听端口随之释放。
#[tauri::command]
pub async fn forward_stop(state: State<'_, SshState>, forward_id: String) -> AppResult<()> {
    forward::stop(state.inner(), &forward_id).await
}

/// 列出某个会话仍在运行的转发。
#[tauri::command]
pub async fn forward_list(state: State<'_, SshState>, id: String) -> AppResult<Vec<ForwardRule>> {
    Ok(forward::list(state.inner(), &id))
}
