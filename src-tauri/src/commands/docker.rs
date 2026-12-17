//! 容器命令：列容器、看日志尾巴、进容器。前两个只读，第三个只开一条交互通道。

use tauri::{AppHandle, State};

use crate::adapters::tauri_sink::sink_of;
use crate::domain::docker::{self, ContainerList, ExecOpened};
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

/// 进容器：在宿主机这条连接上开一条跑 `docker exec -it` 的 PTY 通道。
///
/// `host_id` 是宿主机会话 id（不是新会话），`cols` / `rows` 由终端容器实测给出。
#[tauri::command]
pub async fn docker_exec_open(
    app: AppHandle,
    state: State<'_, SshState>,
    host_id: String,
    container: String,
    cols: Option<u32>,
    rows: Option<u32>,
) -> AppResult<ExecOpened> {
    docker::exec_open(
        sink_of(&app),
        state.inner(),
        &host_id,
        &container,
        cols.unwrap_or(120),
        rows.unwrap_or(32),
    )
    .await
}
