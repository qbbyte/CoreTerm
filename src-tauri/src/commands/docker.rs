//! 容器命令：列容器、看日志尾巴。只读。

use tauri::State;

use crate::domain::docker::{self, ContainerList};
use crate::domain::ssh::SshState;
use crate::error::AppResult;

/// 列 Docker 容器（含已停止的）。没装 / 没权限时 `available=false` 并给出原因。
#[tauri::command]
pub async fn docker_list(state: State<'_, SshState>, id: String) -> AppResult<ContainerList> {
    docker::list(state.inner(), &id).await
}

/// 某个容器的日志尾巴。容器名在 Rust 侧过滤字符后才拼命令。
#[tauri::command]
pub async fn docker_logs(
    state: State<'_, SshState>,
    id: String,
    container: String,
    tail: Option<u32>,
) -> AppResult<String> {
    docker::logs(state.inner(), &id, &container, tail.unwrap_or(200)).await
}
